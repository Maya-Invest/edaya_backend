import 'dart:io';
import 'dart:convert';
import 'package:edaya_api_client/edaya_api_client.dart';
import 'package:edaya_shared/src/api/attendance_call.dart';
import 'teacher.dart' show InterruptedTransport;

Future<void> main(List<String> args) async {
  final tokens = jsonDecode(Platform.environment['EDAYA_PAIR']!);
  final transport = InterruptedTransport();
  final student = args[1];
  SchoolClient mobile(String role) => SchoolClient(
    HttpTransport(
      baseUrl: args.first,
      client: transport,
      getAccessToken: ({required Uri resource}) async => tokens[role] as String,
      getActorKind: () => role,
      getActorId: () => '$role-id',
      getSchoolId: () => 'eden',
      getAcademicYearId: () => 'y1',
    ),
  );
  final teacher = mobile('teacher'), guardian = mobile('guardian');
  try {
    final roster = await teacher.getTeacherClassRoster({
      'classGroupId': 'a',
      'academicYearId': 'y1',
    });
    if (roster['students'].single['id'] != student) throw StateError('roster');
    final occurrence = dailyAttendanceOccurrence('a', '2026-09-07');
    final draft = await teacher.saveAttendanceDraft({
      'occurrence': occurrence,
      'expectedVersion': 0,
      'requestId': 'draft',
      'entries': [
        {
          'studentId': student,
          'status': 'absent',
          'teacherExplanation': 'Private',
          'notes': 'Late bus',
        },
      ],
    });
    final input = {
      'requestId': 'submit',
      'occurrence': occurrence,
      'entries': [],
      'expectedVersion': draft['version'],
    };
    for (final offline in [true, false]) {
      transport.offline = offline;
      transport.loseResponse = !offline;
      try {
        await teacher.submitAttendance(input);
        throw StateError('missing interruption');
      } on SocketException catch (e) {
        if (e.message != (offline ? 'offline' : 'response lost')) rethrow;
      }
    }
    final replay = await teacher.submitAttendance(input);
    final saved = jsonDecode(transport.committed!);
    if (saved['version'] != replay['version'] ||
        replay['version'] != 2 ||
        replay['status'] != 'submitted')
      throw StateError('duplicate submission');
    final selection = {'studentId': student};
    final mark = (await guardian.attendance.listAll(selection)).single;
    if (mark.containsKey('teacherExplanation') ||
        mark['notes'] != 'Late bus' ||
        mark['status'] != 'absent')
      throw StateError('attendance projection');
    final home = await guardian.getGuardianHome({
      ...selection,
      'day': '2026-09-07',
      'classGroupId': 'a',
      'academicYearId': 'y1',
    });
    stdout.writeln(
      jsonEncode({
        'draft': draft['version'],
        'version': replay['version'],
        'state': replay['status'],
        'status': mark['status'],
        'notes': mark['notes'],
        'absent': home['highlights']['cards']['absent'],
      }),
    );
    await stdout.flush();
    if (await stdin
            .transform(utf8.decoder)
            .transform(const LineSplitter())
            .first !=
        'revoked')
      throw StateError('missing signal');
    try {
      await guardian.attendance.listAll(selection);
      throw StateError('guardian still has access');
    } on ApiError catch (e) {
      if (e.status != 401) rethrow;
    }
  } finally {
    transport.close();
  }
}
