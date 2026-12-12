import 'package:edaya_shared/src/api/family_feedback.dart' as feedback;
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

    final summary = (await feedback.listTeacherFeedbackSummaries(
      client,
      academicYearId: 'y1',
      classGroupId: 'a',
      classSubjectId: 'literature-a',
    )).single;
    if (!summary.overallSuppressed ||
        summary.themes != null ||
        summary.completedSlotCount != 1)
      throw StateError('Unexpected feedback summary');
    final detail = await feedback.getTeacherFamilyFeedbackResult(
      client,
      summary.targetId,
    );
    if (detail.questions.length != 2 ||
        detail.questions.any(
          (q) => !q.suppressed || q.nScored != 0 || q.nCannotAssess != 0,
        ) ||
        detail.themes != 'Include more examples')
      throw StateError('incorrect suppression');
  } finally {
    io.close();
  }
}
