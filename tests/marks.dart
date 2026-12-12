import 'dart:convert';
import 'dart:io';
import 'package:edaya_api_client/edaya_api_client.dart';
import 'teacher.dart' show InterruptedTransport;

Future<void> main(List<String> args) async {
  final io = InterruptedTransport();
  try {
    final client = SchoolClient(
      HttpTransport(
        baseUrl: args[0],
        client: io,
        getAccessToken: ({required Uri resource}) async =>
            Platform.environment['EDAYA_TEST_TOKEN'],
        getActorKind: () => 'teacher',
        getActorId: () => 'teacher-id',
        getSchoolId: () => 'eden',
        getAcademicYearId: () => 'y1',
      ),
    );
    final data = jsonDecode(Platform.environment['EDAYA_ASSESSMENT']!);
    final key = data['key'] as Map<String, dynamic>;
    final batch = data['batch'] as Map<String, dynamic>;
    io.loseResponse = true;
    try {
      await client.runListCommand('record-assessment-results', batch);
      throw StateError('expected lost score batch');
    } on SocketException catch (e) {
      if (e.message != 'response lost') rethrow;
    }
    final saved = await client.runListCommand(
      'record-assessment-results',
      batch,
    );
    if (jsonEncode(saved) != io.committed || saved.single['score'] != 15)
      throw StateError('batch changed on retry');
    final review = await client.getAssessmentMarksReview(key);
    if (review['assessment']['marksRevision'] != 4 ||
        review['allowedActions']['submit'] != true)
      throw StateError('submission not ready');
    final page = await client.getTeacherEvaluationList(data['list']);
    if (page['assessments'].single['gradedCount'] != 1)
      throw StateError('missing progress');
    stdout.write(jsonEncode(saved));
  } finally {
    io.close();
  }
}
