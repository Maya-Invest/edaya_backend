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
    const id = 'bulletin';
    final request = {
      'id': id,
      'requestId': 'homeroom',
      'teacherComment': 'Excellent progress',
      'expectedVersion': int.parse(args[1]),
    };
    final page = await client.getClassReportRoster({
      'classGroupId': 'a',
      'periodId': 'p1',
    });
    if (page['totals']['remainingFields'] != 3)
      throw StateError('wrong teacher permissions');
    io.loseResponse = true;
    try {
      await client.writeHomeroomReportComment(request);
      throw StateError('expected lost response');
    } on SocketException catch (e) {
      if (e.message != 'response lost') rethrow;
    }
    final noted = await client.writeHomeroomReportComment(request);
    if (jsonEncode(noted) != io.committed)
      throw StateError('comment replay changed');
    final commented = await client.writeReportCardSectionComments({
      'id': id,
      'requestId': 'comments',
      'expectedVersion': noted['version'],
      'sections': [
        {'sectionId': 'subject:literature', 'comment': 'Good work'},
        {'sectionId': 'module:languages', 'comment': 'Keep reading'},
      ],
    });
    final latest = await client.results.listAll({'id': id}, 1);
    if (latest.single['version'] != commented['version'])
      throw StateError('report revision');
    stdout.write(jsonEncode({'noted': noted, 'commented': commented}));
  } finally {
    io.close();
  }
}
