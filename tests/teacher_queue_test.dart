import 'dart:io';
import 'package:edaya_shared/src/api/planning_data.dart' as planning;
import 'guardian_controller.dart';
import 'dart:convert';

import 'package:drift/native.dart';
import 'package:edaya_api_client/edaya_api_client.dart' as api;
import 'package:edaya_shared/edaya_shared.dart';
import 'package:edaya_teacher_v2/features/classes/daily_attendance_page.dart';
import 'package:edaya_teacher_v2/features/context/teacher_assignment_catalog.dart'
    as assignment;
import 'package:edaya_teacher_v2/features/offline/teacher_outbox_controller.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:shared_preferences/shared_preferences.dart';

class Connection extends http.BaseClient {
  final http.Client inner = http.Client();
  bool offline = false;
  String? drop;
  final commits = <String>[];
  final reads = <String>{};
  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (offline) throw const SocketException('offline');
    final path = request.url.path;
    if (request.url.host != '127.0.0.1') throw StateError('Expected loopback');
    final response = await inner.send(request);
    if (response.statusCode != 200)
      throw StateError('$path returned ${response.statusCode}');
    reads.add(path);
    if (path.endsWith('/$drop')) {
      drop = null;
      commits.add(await response.stream.bytesToString());
      throw const SocketException('response lost');
    }
    return response;
  }

  @override
  void close() => inner.close();
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  HttpOverrides.global = null;
  SharedPreferences.setMockInitialValues({});
  test(
    'Teacher persists an offline edit, restarts, syncs and recovers a lost submission',
    () async {
      final origin = Platform.environment['EDAYA_TEST_ORIGIN']!;
      expect(Uri.parse(origin).host, '127.0.0.1');
      final id = Platform.environment['EDAYA_TEST_STUDENT']!;
      final context = TeacherOutboxContext(
        origin: origin,
        subjectId: Platform.environment['EDAYA_TEST_SUBJECT']!,
        actorKind: 'teacher',
        actorId: 'teacher-id',
        schoolId: 'eden',
        academicYearId: 'y1',
      );
      final connection = Connection();
      addTearDown(connection.close);
      final folder = await Directory.systemTemp.createTemp(
        'edaya_teacher_queue_',
      );
      addTearDown(() => folder.delete(recursive: true));
      final file = File('${folder.path}/pending.sqlite');
      final client = api.SchoolClient(
        api.HttpTransport(
          baseUrl: origin,
          client: connection,
          getAccessToken: ({required Uri resource}) async =>
              Platform.environment['EDAYA_TEST_TOKEN'],
          getSchoolId: () => context.schoolId,
          getActorKind: () => context.actorKind,
          getActorId: () => context.actorId,
          getAcademicYearId: () => context.academicYearId,
        ),
      );
      final events = await planning.fetchTeacherTimetableOccurrences(
        client,
        'teacher-id',
        range: const planning.PlanningDateRange(
          startDate: '2026-11-10',
          endDate: '2026-11-11',
        ),
      );
      ApiBaseUrlConfig.configure(appDefaultUrl: origin);
      await ApiBaseUrlConfig.load();
      expect(ApiBaseUrlConfig.baseUrl, origin);
      await verifySignature(client);
      expect(events.single.teacherName, 'Jules Cole');
      expect(events.single.title, 'Literature workshop');
      expect(events.single.subjectLabel, events.single.title);
      final workspace = (
        account: context.subjectId,
        school: 'eden',
        actor: 'teacher-id',
        year: 'y1',
      );
      for (final combined in [false, true]) {
        connection.reads.clear();
        final catalog = await assignment.readTeacherAssignmentCatalog(
          client,
          workspace,
          useWorkspaceQuery: combined,
        );
        expect(catalog.options.single.classSubjectId, 'literature-a');
        expect(catalog.options.single.subjectLabel, 'Literature');
        expect(catalog.options.single.isHomeroom, isTrue);
        expect(catalog.classes.single.dailyAttendance, isTrue);
        expect(catalog.classes.single.label, 'Class A');
        expect(
          connection.reads.contains(
            '/core/queries/get-teacher-assignment-catalog',
          ),
          combined,
        );
        expect(
          connection.reads.contains('/core/entities/teacher-assignments/list'),
          !combined,
        );
        expect(
          connection.reads.contains('/core/entities/class-subjects/list'),
          !combined,
        );
        expect(
          connection.reads.contains('/core/entities/subjects/list'),
          !combined,
        );
      }
      DriftTeacherOutboxStore open() => DriftTeacherOutboxStore(
        TeacherOutboxDatabase.forTesting(NativeDatabase(file)),
      )..bindContext(context);
      DailyAttendanceController editor(TeacherOutboxStore store) =>
          DailyAttendanceController(
            classId: 'a',
            client: () => client,
            outbox: store,
            schoolDay: DateTime.utc(2026, 9, 8),
          );
      final store = open();
      final register = editor(store);
      await register.load();
      expect(register.rows.value.single['id'], id);
      expect(connection.reads, contains('/core/entities/students/list'));
      connection.offline = true;
      expect(await register.setStatus(id, 'present'), isTrue);
      expect(register.draftPending.value, isTrue);
      await register.finish();
      expect(register.submitted.value, isFalse);
      expect(await store.pendingCount(), 1);
      await register.onClose();
      await store.onClose();
      final persisted = open();
      addTearDown(persisted.onClose);
      final entry = (await persisted.listPending()).single;
      expect(entry.context!.matches(context), isTrue);
      expect(entry.attemptCount, 1);
      final replay = TeacherOutboxController(
        outboxStore: persisted,
        schoolClient: () => client,
        context: () => context,
      );
      addTearDown(replay.onClose);
      connection.offline = false;
      connection.drop = 'save-attendance-draft';
      expect(await replay.syncPending(attendanceOnly: true), 0);
      expect(connection.commits, hasLength(1));
      expect((await persisted.listPending()).single.attemptCount, 2);
      expect(await replay.syncPending(attendanceOnly: true), 1);
      expect(await persisted.pendingCount(), 0);
      final reopened = editor(persisted);
      addTearDown(reopened.onClose);
      await reopened.load();
      expect(reopened.version, 1);
      expect(reopened.rows.value.single['status'], 'present');
      connection.drop = 'submit-attendance';
      await reopened.finish();
      expect(connection.commits, hasLength(2));
      await reopened.finish();
      expect(reopened.submitted.value, isTrue);
      expect(reopened.version, 2);
      await verifyGuardianAttendance(origin, id);
      expect(jsonDecode(connection.commits.last)['version'], 2);
      expect(reopened.rows.value.single['record']['workflowVersion'], 1);
      expect(await persisted.pendingCount(), 0);
    },
  );
}
