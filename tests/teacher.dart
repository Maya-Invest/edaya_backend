import 'dart:io';
import 'dart:convert';
import 'package:edaya_api_client/edaya_api_client.dart';
import 'package:edaya_auth/edaya_auth.dart' as auth;
import 'package:http/http.dart' as http;
import 'package:edaya_shared/src/api/attendance_call.dart';

class InterruptedTransport extends http.BaseClient {
  final inner = http.Client();
  bool offline = false;
  bool loseResponse = false;
  String? committed;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (offline) throw const SocketException('offline');
    final response = await inner.send(request);
    if (loseResponse) {
      loseResponse = false;
      if (response.statusCode != 200) throw StateError('submission failed');
      committed = await response.stream.bytesToString();
      throw const SocketException('response lost');
    }
    return response;
  }

  @override
  void close() => inner.close();
}

Future<void> main(List<String> args) async {
  final transport = InterruptedTransport();
  try {
    final account = auth.AuthClient(baseUrl: args.first, client: transport);
    final login = await account.teacherCode(
      Platform.environment['EDAYA_TEST_TEACHER_CODE']!,
      null,
    );
    if (!login.isSuccess || account.renewalCredential == null) {
      throw StateError('teacher sign-in failed');
    }
    final client = SchoolClient(
      HttpTransport(
        baseUrl: args.first,
        client: transport,
        getAccessToken: account.getAccessToken,
        getActorKind: () => 'teacher',
        getActorId: () => 'teacher-id',
        getSchoolId: () => 'eden',
        getAcademicYearId: () => 'y1',
      ),
    );
    final device = {
      'appId': 'teacher',
      'installationId': 'mobile',
      'provider': 'apns',
    };
    await client.registerPushDevice({...device, 'token': 'local'});
    await client.unregisterPushDevice(device);
    if ((await client.businessPreferences())['pushEnabled'] != false) {
      throw StateError('teacher messaging defaults');
    }
    final profiles = await client.authorizationProfiles();
    if (profiles.single['actorId'] != 'teacher-id') {
      throw StateError('unexpected teacher identity');
    }
    final school = await client.schools.get('eden');
    final years = await client.academicYears.listAll(null, 1);
    if (school['timeZone'] != 'Africa/Abidjan' || years.length != 2) {
      throw StateError('unexpected school catalog');
    }
    final threads = await client.runQuery('list-conversations', {});
    if (threads['total'] != 2 ||
        (await client.getUnreadConversationCount({}))['count'] != 0) {
      throw StateError('teacher conversations');
    }
    final messages = await client.getDeliveryInbox({});
    if (messages['unreadCount'] != 1 ||
        (messages['items'] as List).single['id'] != 'teacher-note') {
      throw StateError('teacher inbox scope');
    }
    final marked = await client.markDeliveryRead({
      'deliveryId': 'teacher-note',
    });
    if (marked['status'] != 'read' ||
        (await client.getDeliveryInbox({}))['unreadCount'] != 0) {
      throw StateError('teacher unread count');
    }
    final access = await client.effectiveGrants();
    final schedule = {
      'startDate': '2026-11-10',
      'endDate': '2026-11-11',
      'teacherId': 'teacher-id',
    };
    final teacherCalendar = await client.getTeacherTimetable(schedule);
    final history = await client.getTeacherSessionHistory({
      ...schedule,
      'academicYearId': 'y1',
    });
    if ((teacherCalendar['events'] as List).single['title'] !=
            'Literature workshop' ||
        (history['entries'] as List).single['attendanceComplete'] != false ||
        (await client.lessonSessions.get('lesson-1'))['classGroupId'] != 'a') {
      throw StateError('teacher calendar or history mismatch');
    }
    final edit = await client.updateTeacherSelfProfile({
      'firstName': 'Jules',
      'lastName': 'Cole',
      'phone': '  01234  ',
    });
    if (edit['phone'] != '01234' ||
        (await client.teachers.get('teacher-id'))['phone'] != '01234') {
      throw StateError('teacher profile edit failed');
    }
    final catalog = await client.getTeacherAssignmentCatalog({
      'academicYearId': 'y1',
    });
    if ((catalog['assignments'] as List).length != 3 ||
        (catalog['classes'] as List).single['id'] != 'a' ||
        (catalog['subjects'] as List).single['name'] != 'Literature' ||
        (catalog['classSubjects'] as List).single['id'] != 'literature-a') {
      throw StateError('unexpected teacher catalog');
    }
    final logbook = jsonDecode(Platform.environment['EDAYA_LOGBOOK']!);
    final entry = logbook['entry'] as Map<String, dynamic>;
    final selection = {
      'classGroupId': 'a',
      'classSubjectId': 'literature-a',
      'view': 'recorded',
    };
    if ((await client.getTeacherLogbook(selection))['items'].isNotEmpty)
      throw StateError('empty logbook expected');
    transport.loseResponse = true;
    try {
      await client.saveTeacherLogbook(entry);
      throw StateError('expected lost logbook response');
    } on SocketException catch (e) {
      if (e.message != 'response lost') rethrow;
    }
    final bookSaved = await client.saveTeacherLogbook(entry);
    if (jsonEncode(bookSaved) != transport.committed ||
        bookSaved['version'] != 1)
      throw StateError('logbook was recorded twice');
    final state = await client.getTeacherWorkflowState({
      'proposal': entry['proposal'],
      'legacyReceipt': {'command': 'saveTeacherLogbook', 'body': entry},
    });
    if (state['delivered'] != true || state['history'].length != 1)
      throw StateError('logbook receipt was lost');
    final page = await client.getTeacherLogbook(selection);
    final item = page['items'].single;
    final expected = logbook['page']['items'].single;
    if (page['nextCursor'] != null ||
        item.length != expected.length ||
        expected.keys.any((key) => expected[key] != item[key]))
      throw StateError('logbook pagination mismatch');
    final progress = await client.classSubjectProgress.listAll({
      'lessonSessionId': 'workshop',
    });
    if (progress.length != 2) throw StateError('missing progress rows');
    final resources = {
      'ch-one': client.subjectMatters,
      'csm-literature-a-ch-one': client.classSubjectMatters,
      progress.first['id'] as String: client.classSubjectProgress,
      'teacher-id': client.teachers,
      'home-a': client.teacherAssignments,
      'literature-a': client.classSubjects,
      'literature': client.subjects,
    };
    for (final MapEntry(:key, :value) in resources.entries) {
      final filter = {'id': key};
      final record = await value.get(key);
      final one = await value.one(filter);
      final records = await value.listAll(filter);
      if (record['id'] != key ||
          one['id'] != key ||
          records.single['id'] != key ||
          (await value.count(filter))['count'] != 1) {
        throw StateError('unexpected teaching record for $key');
      }
    }
    if ((await client.teacherAssignments.listAll({
      'teacherId': 'someone-else',
    })).isNotEmpty) {
      throw StateError('teacher assignments leaked');
    }
    try {
      await client.getTeacherAssignmentCatalog({'academicYearId': 'y2'});
      throw StateError('unexpected catalog in another academic year');
    } on ApiError catch (error) {
      if (error.status != 403) rethrow;
    }
    if (access.kind != 'teacher' ||
        access.schoolId != 'eden' ||
        access.grants.isEmpty) {
      throw StateError('unexpected grants');
    }
    final roster = await client.getTeacherClassRoster({
      'classGroupId': 'a',
      'academicYearId': 'y1',
    });
    if (roster['attendanceMode'] != 'daily' ||
        (roster['students'] as List).single['id'] != args[1]) {
      throw StateError('unexpected roster');
    }
    final occurrence = dailyAttendanceOccurrence('a', '2026-09-07');
    final draft = {
      'requestId': 'draft-1',
      'occurrence': occurrence,
      'expectedVersion': 0,
      'entries': [
        {
          'studentId': args[1],
          'status': 'absent',
          'notes': 'Late bus',
          'teacherExplanation': 'Teacher only',
        },
      ],
    };
    final saved = await client.saveAttendanceDraft(draft);
    if (saved['version'] != 1 || saved['status'] != 'draft')
      throw StateError('draft was not saved');
    Future<void> conflict(Map<String, dynamic> body, String code) async {
      try {
        await client.submitAttendance(body);
      } on ApiError catch (e) {
        if (e.status == 409 && (e.body as Map)['code'] == code) return;
        rethrow;
      }
      throw StateError('expected conflict $code');
    }

    final submit = {
      ...draft,
      'requestId': 'final-1',
      'entries': [],
      'expectedVersion': 1,
    };
    await conflict({
      ...submit,
      'expectedVersion': 0,
    }, 'ATTENDANCE_VERSION_CONFLICT');
    final queued = jsonEncode(submit);
    Future<void> interrupted(String message) async {
      try {
        await client.runCommand(
          AttendanceCallCommands.submit,
          jsonDecode(queued),
        );
      } on SocketException catch (error) {
        if (error.message == message) return;
        rethrow;
      }
      throw StateError('expected network interruption');
    }

    transport.offline = true;
    await interrupted('offline');
    transport.offline = false;
    transport.loseResponse = true;
    await interrupted('response lost');
    final pair = await Future.wait([
      client.submitAttendance(submit),
      client.submitAttendance(submit),
    ]);
    if (jsonEncode(pair.first) !=
            jsonEncode(jsonDecode(transport.committed!)) ||
        jsonEncode(pair.first) != jsonEncode(pair.last) ||
        pair.first['version'] != 2 ||
        pair.first['status'] != 'submitted')
      throw StateError('replay changed');
    await conflict({
      ...submit,
      'entries': draft['entries'],
    }, 'COMMAND_REPLAY_CONFLICT');
    await conflict({...submit, 'requestId': 'new'}, 'CORRECTION_REQUIRED');
    final call = await client.getAttendanceCall({'occurrence': occurrence});
    final status = await client.getTeacherDailyAttendanceStatus({
      'classGroupId': 'a',
      'date': '2026-09-07',
    });
    if (status['submitted'] != true ||
        (call['records'] as List).single['teacherExplanation'] !=
            'Teacher only' ||
        (call['records'] as List).single['workflowVersion'] != 1 ||
        (call['records'] as List).single['status'] != 'absent' ||
        call['version'] != 2)
      throw StateError('submission missing');
    final change = {
      'requestId': 'attendance-change',
      'reason': 'Mistake',
      'expectedVersion': 1,
      'proposal': {
        'workflow': 'attendance',
        'targetId': call['records'].single['id'],
        'status': 'present',
        'notes': null,
        'teacherExplanation': 'Here',
      },
    };
    final correction = await client.requestTeacherCorrection(change);
    if (correction['status'] != 'pending' ||
        (await client.getAttendanceCall({
              'occurrence': occurrence,
            }))['records'].single['pendingCorrection']['id'] !=
            correction['id'])
      throw StateError('missing correction');
    final incident = jsonDecode(Platform.environment['EDAYA_INCIDENT']!);
    final reported = await client.recordIncident(incident['incident']);
    final linked = await client.addStudentInvolvement(incident['link']);
    final authored = await client.getTeacherIncidents({'classGroupId': 'a'});
    final detail = await client.getTeacherIncidentDetail({
      'classGroupId': 'a',
      'incidentId': reported['id'],
    });
    if (authored['items'].single['id'] != reported['id'] ||
        reported['reporterId'] != 'teacher-id' ||
        linked['studentId'] != args[1] ||
        detail['eligibility']['version'] != 0 ||
        detail['eligibility']['official']['studentIds'].single != args[1])
      throw StateError('missing incident');
    transport.loseResponse = true;
    try {
      await client.editTeacherIncident(incident['edit']);
      throw StateError('expected incident response loss');
    } on SocketException catch (e) {
      if (e.message != 'response lost') rethrow;
    }
    final edited = await client.editTeacherIncident(incident['edit']);
    if (jsonEncode(edited) != transport.committed ||
        edited['version'] != 1 ||
        edited['history'].length != 1)
      throw StateError('incident edit recorded twice');
    if (!(await account.signOut()).isSuccess) {
      throw StateError('teacher sign-out failed');
    }
    print(
      'PASS Dart teacher sign-in, roster, draft, conflict, offline and lost-response retries, private explanation and status',
    );
  } finally {
    transport.close();
  }
}
