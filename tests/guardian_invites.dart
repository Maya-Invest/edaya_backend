import 'dart:io';
import 'dart:convert';
import 'package:edaya_api_client/edaya_api_client.dart';
import 'package:edaya_auth/edaya_auth.dart' as auth;
import 'package:http/http.dart' as http;

Future<void> main(List<String> args) async {
  final transport = http.Client();
  try {
    final account = auth.AuthClient(baseUrl: args.first, client: transport);
    const email = 'native@example.com';
    final sent = await account.sendEmailOtp(email: email);
    if (!sent.isSuccess) throw StateError('Guardian invitation sign-in failed');
    stdout.writeln('otp');
    await stdout.flush();
    final code = await stdin
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .first
        .timeout(const Duration(seconds: 15));
    final login = await account.signInWithEmailOtp(email: email, otp: code);
    if (!login.isSuccess) throw StateError('Invalid OTP');
    final school = SchoolClient(
      HttpTransport(
        baseUrl: args.first,
        client: transport,
        getAccessToken: account.getAccessToken,
      ),
    );
    final pending = (await school.listMyInvitations())['invitations'] as List;
    if (pending.single['id'] != args[1] ||
        pending.single['inviteeName'] != 'Jo Key') {
      throw StateError('Invitation unavailable');
    }
    final result = await school.acceptMyInvitation(invitationId: args[1]);
    if (result['kind'] != 'guardian' ||
        result['entity']['id'] != 'guardian-offer') {
      throw StateError('Incorrect account linkage');
    }
    if (((await school.listMyInvitations())['invitations'] as List)
        .isNotEmpty) {
      throw StateError('Accepted invitation still pending');
    }
  } finally {
    transport.close();
  }
}
