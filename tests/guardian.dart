import 'dart:async';
import 'package:edaya_shared/src/api/family_feedback.dart' as feedback;
import 'dart:convert';
import 'dart:io';

import 'package:edaya_api_client/edaya_api_client.dart';
import 'package:edaya_auth/edaya_auth.dart' as auth;
import 'package:http/http.dart' as http;

Future<void> main(List<String> args) async {
  final transport = http.Client();
  final signals = StreamIterator(
    stdin.transform(utf8.decoder).transform(const LineSplitter()),
  );
  Future<String> waitFor(String phase) async {
    stdout.writeln(phase);
    await stdout.flush();
    if (!await signals.moveNext().timeout(const Duration(seconds: 120))) {
      throw StateError('test interrupted');
    }
    return signals.current;
  }

  try {
    final account = auth.AuthClient(baseUrl: args.first, client: transport);
    const email = 'test-user@example.com';
    final sent = await account.sendEmailOtp(email: email);
    if (!sent.isSuccess) throw StateError('guardian OTP request failed');
    final login = await account.signInWithEmailOtp(
      email: email,
      otp: await waitFor('otp'),
    );
    if (!login.isSuccess) throw StateError('guardian sign-in failed');
    final restored = auth.AuthClient(baseUrl: args.first, client: transport);
    restored.restoreRenewalCredential(account.renewalCredential!);
    if ((await restored.getSession()).data == null) {
      throw StateError('session restoration failed');
    }
    String? year;
    final client = SchoolClient(
      HttpTransport(
        baseUrl: args.first,
        client: transport,
        getAccessToken: restored.getAccessToken,
        getActorKind: () => 'guardian',
        getActorId: () => 'guardian-id',
        getSchoolId: () => 'eden',
        getAcademicYearId: () => year,
      ),
    );
    var deniedStatus = 403;
    Future<void> denied(Future<dynamic> call) async {
      try {
        await call;
      } on ApiError catch (error) {
        if (error.status == deniedStatus) return;
        rethrow;
      }
      throw StateError('unexpected access');
    }

    final threads = await client.runQuery('list-conversations', {'limit': 1});
    if (threads['total'] != 3 ||
        threads['unreadCount'] != 2 ||
        (await client.getUnreadConversationCount({}))['count'] != 2) {
      throw StateError('family conversations');
    }
    final conversationId = (threads['items'] as List).single['id'];
    await client.runQuery('get-conversation', {
      'conversationId': conversationId,
    });
    final page = await client.getDeliveryInbox({'limit': 1});
    final second = await client.getDeliveryInbox({
      'cursor': page['nextCursor'],
    });
    final deliveries = await client.messageDeliveries.listAll({
      'recipientKind': 'guardian',
    }, 1);
    final alerts = deliveries
        .where((v) => v['eventKey'] != 'conversation.message')
        .toList();
    final noticeIds = [
      ...page['items'] as List,
      ...second['items'] as List,
    ].map((v) => v['id']).toList();
    if (page['unreadCount'] !=
            alerts.where((v) => v['status'] != 'read').length ||
        noticeIds.length != alerts.length ||
        !noticeIds.contains('archive') ||
        noticeIds.toSet().length != noticeIds.length ||
        !alerts.every((v) => noticeIds.contains(v['id'])) ||
        second['nextCursor'] != null) {
      throw StateError('guardian paging');
    }
    if (deliveries
                .where((v) => !v['id'].toString().startsWith('delivery:v2:'))
                .length !=
            3 ||
        deliveries
                .where((v) => v['eventKey'] == 'assessment.result_recorded')
                .length !=
            2 ||
        !deliveries.any((v) => v['eventKey'] == 'conversation.message') ||
        (await client.messageDeliveries.get('notice'))['status'] != 'read') {
      throw StateError('guardian fallback');
    }
    await denied(client.markDeliveryRead({'deliveryId': 'teacher-note'}));
    final prefs = await client.businessPreferences();
    if (prefs['customEmail'] != 'school.messaging@example.test' ||
        prefs['pushEnabled'] != true) {
      throw StateError('school preferences lost');
    }
    final restoredContact = await client.updateBusinessPreferences({
      'emailSource': 'use_sign_in',
    });
    if (restoredContact['primaryEmail'] != 'test-user@example.com' ||
        restoredContact['emailSource'] != 'use_sign_in') {
      throw StateError('primary contact');
    }
    final student = args[1];
    final links = await client.guardianLinks.listAll({
      'guardianId': 'guardian-id',
    }, 1);
    if (links.length != 2 ||
        links.singleWhere(
              (link) => link['studentId'] == student,
            )['receivesAttendanceAlerts'] !=
            false ||
        links.singleWhere(
              (link) => link['studentId'] != student,
            )['receivesAttendanceAlerts'] !=
            true) {
      throw StateError('unexpected per-child alert settings');
    }
    final choices = await client.getGuardianChildChoices({});
    final placement = (choices['enrollments'] as List).single;
    if ((choices['children'] as List).length != 2 ||
        placement['studentId'] != student ||
        placement['classLabel'] != 'Class A') {
      throw StateError('unexpected child selection');
    }
    year = 'y1';
    final curriculum = {
      'studentId': student,
      'academicYearId': 'y1',
      'classSubjectId': 'literature-a',
      'view': 'logbook',
    };
    final lookup = {'assessmentId': 'essay', 'studentId': student};
    final result = await client.getGuardianAssessmentResult(lookup);
    if (result['mark']['score'] != 16 ||
        result['mark']['rank'] != 1 ||
        (await client.assessmentResults.list(lookup)).single['revision'] != 2)
      throw StateError('wrong submitted mark');
    final child = {'studentId': student, 'periodId': 'p1'};
    final subject = {...child, 'subjectId': 'literature'};
    final lesson = {
      'studentId': student,
      'academicYearId': 'y1',
      'occurrenceId': 'workshop',
      'kind': 'lesson',
    };
    final overview = await client.getGuardianPeriodOverview(child);
    final marks = await client.getGuardianSubjectMarks(subject);
    final grades = await client.getGuardianPeriodResults(child);
    final detail = await client.getGuardianOccurrenceDetail(lesson);
    if (overview['state'] != 'provisional' ||
        overview['average'] != null ||
        overview['calculationReady'] != false ||
        marks['marks'].single['score'] != 16 ||
        grades['marks'].single['id'] != 'score' ||
        detail['occurrence']['logbook']['content'] != 'Poetry and prose') {
      throw StateError('wrong family results');
    }
    final book = await client.getGuardianCurriculum(curriculum);
    if (book['sessions'].single['id'] != 'workshop' ||
        book['progress'].length != 2 ||
        book['links'].length != 2 ||
        (book['progress'] as List).any(
          (p) => p.containsKey('recordedByStaffId'),
        ))
      throw StateError('unexpected logbook');
    final progress = await client.getGuardianCurriculum({
      ...curriculum,
      'view': 'progress',
    });
    if (progress['sessions'].isNotEmpty ||
        progress['progress'].isNotEmpty ||
        progress['matters'].length != 2)
      throw StateError('unexpected progress view');
    await denied(
      client.getGuardianCurriculum({...curriculum, 'studentId': 's3'}),
    );
    final query = {'studentId': student};
    final selected = {
      ...query,
      'academicYearId': 'y1',
      'day': '2026-09-07',
      'classGroupId': 'a',
    };
    final today = await client.getGuardianHome(selected);
    final highlights = await client.getGuardianHighlights(selected);
    final schedule = {
      'studentId': student,
      'startDate': '2026-09-07',
      'endDate': '2026-09-08',
    };
    final calendar = await client.getStudentTimetable(schedule);
    if (highlights['cards']['absent'] != 1 ||
        highlights['cards']['late'] != 0 ||
        highlights['cards']['unread'] !=
            deliveries.where((d) => d['status'] != 'read').length ||
        jsonEncode(highlights) != jsonEncode(today['highlights']) ||
        (today['events'] as List).isNotEmpty ||
        (calendar['events'] as List).isNotEmpty) {
      throw StateError('unexpected guardian dashboard');
    }
    await denied(client.getGuardianHome({...selected, 'studentId': 's3'}));
    await denied(
      client.getGuardianHighlights({...selected, 'academicYearId': 'y2'}),
    );
    await denied(client.getStudentTimetable({...schedule, 'studentId': 's3'}));
    final selection = {...schedule, 'academicYearId': 'y1'};
    final sessions = await client.getStudentSessionHistory(selection);
    final entry = (sessions['entries'] as List).single;
    if (entry['kind'] != 'daily' ||
        entry['attendance']['status'] != 'absent' ||
        entry['attendance'].containsKey('teacherExplanation') ||
        entry['attendanceComplete'] != null) {
      throw StateError('unexpected session history');
    }
    await denied(
      client.getStudentSessionHistory({...selection, 'studentId': 's3'}),
    );
    final rows = await client.attendance.listAll(query, 1);
    final row = rows.single;
    if (row['studentId'] != student ||
        row['status'] != 'absent' ||
        row.containsKey('teacherExplanation') ||
        row.containsKey('workflowVersion') ||
        row['notes'] != 'Late bus') {
      throw StateError('unexpected attendance');
    }
    final ids = {
      'id': {
        r'$in': [row['sheetId']],
      },
    };
    final sheet = (await client.attendanceSheets.listAll(ids)).single;
    if (sheet['date'] != '2026-09-07T00:00:00.000Z' ||
        (sheet['history'] as List).isNotEmpty ||
        (sheet['rosterStudentIds'] as List).isNotEmpty ||
        (sheet['draftEntries'] as List).isNotEmpty) {
      throw StateError('unexpected attendance detail');
    }
    await denied(client.attendance.list({'studentId': 's3'}));
    year = 'y2';
    await denied(client.getGuardianCurriculum(curriculum));
    if ((await client.attendance.list(query)).isNotEmpty ||
        (await client.attendanceSheets.listAll(ids)).isNotEmpty) {
      throw StateError('wrong academic year');
    }
    year = 'y1';
    // Keep this client and access token alive while the staff web client revokes access.
    if (await waitFor('ready') != 'survey')
      throw StateError('opening interrupted');
    final campaign = (await feedback.listGuardianFamilyFeedbackCampaigns(
      client,
      studentId: student,
    )).single;
    final target = campaign.targets.single;
    Future<feedback.GuardianFamilyFeedbackQuestionnaire> questionnaire() =>
        feedback.getGuardianFamilyFeedbackQuestionnaire(
          client,
          campaignId: campaign.campaignId,
          studentId: student,
          targetId: target.id,
          locale: 'en',
        );
    final instrument = (await questionnaire()).instrument!;
    if (!instrument.allowComment ||
        instrument.items.length != 2 ||
        target.state != 'open')
      throw StateError('missing questions');
    final receipt = await feedback.submitFamilyFeedbackResponse(
      client,
      campaignId: campaign.campaignId,
      studentId: student,
      targetId: target.id,
      requestId: 'rating',
      answers: {'pace': 5, 'examples': 'cannot_assess'},
      comment: 'More workbook examples please.',
    );
    if (receipt != feedback.FamilyFeedbackReceipt.recorded ||
        (await questionnaire()).slotState != 'completed')
      throw StateError('receipt missing');
    if (await waitFor('rated') != 'fees')
      throw StateError('payment interrupted');
    final fees = {'studentId': student, 'academicYearId': 'y1'};
    final balance = await client.getGuardianFeesSummary(fees);
    final paid = await client.getGuardianSettlements({...fees, 'limit': 1});
    final receiptDetail = await client.getGuardianPaymentDetail({
      ...fees,
      'paymentId': 'bank',
    });
    final tuition = await client.studentCharges.get('tuition');
    final visibleCharges = await client.studentCharges.list({
      'studentId': student,
    });
    if (balance['outstanding'] != 470 ||
        balance['paid'] != 500 ||
        paid['payments'].single['amount'] != 200 ||
        receiptDetail['payment']['method'] != 'bank_transfer' ||
        tuition['allocatedAmount'] != 380 ||
        visibleCharges.length != 2)
      throw StateError('payment read mismatch');
    await denied(client.getGuardianFeesSummary({...fees, 'studentId': 's3'}));
    if (await waitFor('balances') != 'published')
      throw StateError('publication interrupted');
    final events = await client.calendarEvents.list({'academicYearId': 'y1'});
    if (events.length != 2 || events.first['title'] != 'Open evening')
      throw StateError('class calendar');
    await denied(
      client.studentHealthProfiles.list({'studentId': child['studentId']}),
    );
    await denied(client.studentNotes.list({'studentId': child['studentId']}));
    final publication = await client.getGuardianPeriodResults(child);
    final report = await client.results.get('bulletin');
    if (publication['state'] != 'published' ||
        publication['teacherComment'] != 'Excellent progress' ||
        publication['average'] != 160 ||
        report['status'] != 'published' ||
        report['sectionResults'].single['comment'] != 'Keep reading')
      throw StateError('incomplete publication');
    if (await waitFor('checked') != 'revised')
      throw StateError('correction interrupted');
    final corrected = await client.getGuardianPeriodResults(child);
    if (corrected['teacherComment'] != 'Shows initiative' ||
        corrected['average'] != 160) {
      throw StateError('report comments did not switch');
    }
    final signal = await waitFor('updated');
    if (signal != 'revoked') throw StateError('revocation interrupted');
    deniedStatus = 401;
    await denied(client.getGuardianFeesSummary(fees));
    await denied(client.studentCharges.get('tuition'));
    await denied(questionnaire());
    await denied(client.getGuardianAssessmentResult(lookup));
    await denied(client.results.get('bulletin'));
    await denied(client.getGuardianPeriodOverview(child));
    await denied(client.getGuardianSubjectMarks(subject));
    await denied(client.getGuardianPeriodResults(child));
    await denied(client.getGuardianOccurrenceDetail(lesson));
    await denied(client.assessmentResults.list(lookup));
    await denied(client.attendance.list(query));
    await denied(client.getGuardianCurriculum(curriculum));
    await denied(client.attendanceSheets.listAll(ids));
    await denied(
      client.runQuery('get-conversation', {'conversationId': conversationId}),
    );
    await denied(client.getUnreadConversationCount({}));
    await denied(client.businessPreferences());
    await denied(client.getDeliveryInbox({}));
    await denied(client.messageDeliveries.get('notice'));
    await denied(client.markDeliveryRead({'deliveryId': 'notice'}));
    await denied(client.getGuardianChildChoices({}));
    await denied(client.getGuardianHome(selected));
    await denied(client.guardianLinks.listAll({'guardianId': 'guardian-id'}));
    if (!(await restored.signOut()).isSuccess)
      throw StateError('sign-out failed');
  } finally {
    await signals.cancel();
    transport.close();
  }
}
