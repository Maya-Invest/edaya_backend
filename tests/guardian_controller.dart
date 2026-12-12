import 'dart:io';
import 'package:edaya_guardian_v2/features/child_profile/child_profile_controller.dart';
import 'package:edaya_teacher_v2/features/signature/teacher_signature_controller.dart';
import 'package:edaya_api_client/edaya_api_client.dart' as api;
import 'package:edaya_auth/edaya_auth.dart';
import 'package:edaya_guardian_v2/features/auth/session_storage.dart';
import 'package:edaya_guardian_v2/features/context/academic_year_controller.dart';
import 'package:edaya_guardian_v2/features/context/student_context_controller.dart';
import 'package:edaya_guardian_v2/features/calendar/attendance_controller.dart';
import 'package:edaya_guardian_v2/features/home/dashboard_controller.dart'
    as home;
import 'package:edaya_shared/edaya_shared.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:levit_flutter/levit_flutter.dart';
import 'package:http/http.dart' as http;

// Supply the already signed-in account. The app resolves its school grants,
// child choices, academic year and attendance using the Worker.
class _SelectedAccount extends Fake implements AppSessionController {
  _SelectedAccount(String subject, api.EffectiveGrantsResponse roles)
    : user = LxVar<AuthUser?>(
        AuthUser(id: subject, email: 'test-user@example.com'),
      ),
      grants = LxVar<api.EffectiveGrantsResponse?>(roles);
  @override
  final LxVar<AuthUser?> user;
  @override
  final LxVar<api.EffectiveGrantsResponse?> grants;
  @override
  bool get isAuthenticated => user.value != null;
  @override
  String? get schoolIdHeader => grants.value?.schoolId;
  @override
  String? get actorIdHeader => grants.value?.actorId;
}

Future<void> verifyGuardianAttendance(String origin, String id) async {
  final transport = http.Client();
  addTearDown(transport.close);
  final client = api.SchoolClient(
    api.HttpTransport(
      baseUrl: origin,
      client: transport,
      getAccessToken: ({required Uri resource}) async =>
          Platform.environment['EDAYA_GUARDIAN_TOKEN'],
      getSchoolId: () => 'eden',
      getActorKind: () => 'guardian',
      getActorId: () => 'guardian-id',
      getAcademicYearId: () => 'y1',
    ),
  );
  final account = _SelectedAccount(
    Platform.environment['EDAYA_GUARDIAN_SUBJECT']!,
    await client.effectiveGrants(),
  );
  final local = SessionStorage();
  final year = AcademicYearController(
    session: account,
    sessionStorage: local,
    schoolClient: () => client,
  );
  addTearDown(year.onClose);
  final context = StudentContextController(
    session: account,
    sessionStorage: local,
    schoolClient: () => client,
    academicYear: year,
  );
  addTearDown(context.onClose);
  await context.initializeFromSession(
    preferredStudentId: id,
    preferredYearId: 'y1',
  );
  expect(context.errorMessage.value, isEmpty);
  expect(context.verifiedSelection?.studentId, id);
  expect(context.verifiedSelection?.academicYearId, 'y1');
  for (final combined in [false, true]) {
    final dashboard = home.DashboardController(
      client: client,
      studentId: id,
      yearId: 'y1',
      schoolId: 'eden',
      classGroupId: 'a',
      useWorkspaceQuery: combined,
    );
    try {
      dashboard.setVisible(true);
      await dashboard.refresh();
      expect(dashboard.errors.value, isEmpty);
      expect(dashboard.highlights.value['absent'], 1);
      expect(dashboard.highlights.value['balance'], 0);
      expect(dashboard.sessions.value, isEmpty);
    } finally {
      await dashboard.onClose();
    }
  }
  final attendance = AttendanceListController(
    studentContext: context,
    schoolClient: () => client,
  );
  addTearDown(attendance.onClose);
  await attendance.loadAttendance();
  expect(attendance.errorMessage.value, isEmpty);
  final records = attendance.records.value;
  expect(records.map((record) => record.status), ['present', 'absent']);
  expect(records.map((record) => record.date), [
    DateTime.utc(2026, 9, 8),
    DateTime.utc(2026, 9, 7),
  ]);
  final profile = ChildProfileController(
    schoolClient: () => client,
    studentContext: context,
    academicYear: year,
  );
  addTearDown(profile.onClose);
  await profile.load();
  expect(profile.photoError.value, isEmpty);
  expect(profile.papersError.value, isEmpty);
  final photo = await File(
    Platform.environment['EDAYA_TEST_IMAGES']! + '.jpg',
  ).readAsBytes();
  expect(
    await profile.submitPortrait(photo),
    isTrue,
    reason: profile.statusMessage.value,
  );
  expect(profile.ownSubmission, isNotNull);
  expect(
    await profile.withdrawPending(),
    isTrue,
    reason: profile.statusMessage.value,
  );
  expect(profile.ownSubmission, isNull);
  final sibling = id == 's1' ? 's2' : 's1';
  await context.selectStudent(sibling);
  expect(context.activeStudentId, sibling);
  await attendance.loadAttendance();
  expect(attendance.records.value, isEmpty);
  expect(attendance.errorMessage.value, isEmpty);
}

Future<void> verifySignature(api.SchoolClient client) async {
  final teacher = _SelectedAccount(
    Platform.environment['EDAYA_TEST_SUBJECT']!,
    await client.effectiveGrants(),
  );
  final controller = TeacherSignatureController(
    session: teacher,
    schoolClient: () => client,
  );
  addTearDown(controller.onClose);
  final bytes = await File(
    Platform.environment['EDAYA_TEST_IMAGES']! + '.png',
  ).readAsBytes();
  controller.setDraft(bytes);
  expect(await controller.save(), isTrue, reason: controller.error.value);
  await controller.load();
  expect(controller.error.value, isEmpty);
  expect(controller.currentImage.value, bytes);
  expect(await controller.remove(), isTrue);
  expect(controller.currentAttachmentId.value, isNull);
}
