// Use the apps' own Dart transport, generated methods and conditional cache.
import 'dart:convert';
import 'dart:io';

import 'package:edaya_api_client/edaya_api_client.dart';
import 'package:http/http.dart' as http;

Future<void> main(List<String> arguments) async {
  final config = jsonDecode(File(arguments[0]).readAsStringSync());
  final rounds = int.parse(arguments[1]);
  final pool = http.Client();
  SchoolClient client(dynamic profile) => SchoolClient(
    HttpTransport(
      baseUrl: profile['base'],
      client: pool,
      getAccessToken: ({required Uri resource}) async => profile['accessToken'],
      getActorKind: () => profile['kind'],
      getActorId: () => profile['actorId'],
      getSchoolId: () => profile['schoolId'],
      getAcademicYearId: () => profile['year'],
    ),
  );
  final clients = {
    for (final key in ['ts', 'rust'])
      key: {
        for (final role in ['teacher', 'guardian'])
          role: client(config[key][role]),
      },
  };
  const term = {'academicYearId': '2025-ci'};
  const group = {...term, 'classGroupId': 'ci-6a'};
  const dates = {'startDate': '2026-09-14', 'endDate': '2026-09-19'};
  const child = {...group, 'studentId': 'ci-s1', 'day': '2026-09-17'};
  final samples = <Map<String, dynamic>>[];
  try {
    for (var i = -2; i < rounds; i++) {
      for (final key in (i.isEven ? ['ts', 'rust'] : ['rust', 'ts'])) {
        for (final role in ['teacher', 'guardian']) {
          final api = clients[key]![role]!;
          final clock = Stopwatch()..start();
          String status = 'ok';
          try {
            if (role == 'teacher') {
              final catalog = await api.getTeacherAssignmentCatalog(term);
              final students = await api.getTeacherClassRoster(group);
              final timetable = await api.getTeacherTimetable({
                'startDate': '2026-09-14',
                'endDate': '2026-09-15',
                'teacherId': 'ci-t1',
              });
              if (catalog['assignments'].length != 8 ||
                  students['students'].length != 6 ||
                  timetable['events'].length != 2)
                status = 'content';
            } else {
              final choices = await api.getGuardianChildChoices({});
              final home = await api.getGuardianHome(child);
              final timetable = await api.getStudentTimetable({
                ...dates,
                'studentId': 'ci-s1',
              });
              if (choices['children'].length != 2 ||
                  home['events'].length != 2 ||
                  timetable['events'].length != 5)
                status = 'content';
            }
          } on ApiError catch (e) {
            status = e.status.toString();
          } catch (e) {
            status = e.runtimeType.toString();
          }
          clock.stop();
          if (i >= 0)
            samples.add({
              'key': key,
              'name': role,
              'round': i,
              'status': status,
              'ms': clock.elapsedMicroseconds / 1000,
            });
        }
      }
    }
    stdout.write(jsonEncode(samples));
  } finally {
    pool.close();
  }
}
