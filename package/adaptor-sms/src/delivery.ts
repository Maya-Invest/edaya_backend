import type { OtpMessage, OtpPhonePort } from "@edaya/account";
import type { BusinessMessage, BusinessPhonePort, InvitationMessage, InvitationPhonePort, SubmissionResult } from "@edaya/core";
import type { SmsRouterPort } from "./provider";
import { smsMessageReference } from "@edaya/core";

class SmsDelivery {
  constructor(private readonly router: SmsRouterPort) {}
  supports(phone: string): boolean { return this.router.supports(phone); }
  protected async submit(destination: string, body: string, attemptId: string): Promise<SubmissionResult> {
    const result = await this.router.send({ to: destination, body, attemptId });
    return result.status === "accepted"
      ? { status: "accepted", providerMessageId: smsMessageReference(result.providerId, result.messageId) }
      : result;
  }
}

export class SmsOtpPhone extends SmsDelivery implements OtpPhonePort {
  sendOtpPhone(message: OtpMessage): Promise<SubmissionResult> {
    const body = message.locale === "en"
      ? `Your EDAYA verification code is ${message.code}. Valid for ${message.validityMinutes} minutes. Use the most recent code.`
      : `Votre code de verification EDAYA est ${message.code}. Valable ${message.validityMinutes} minutes. Utilisez le dernier code recu.`;
    return this.submit(message.destination, body, message.attemptId);
  }
}
export class SmsInvitationPhone extends SmsDelivery implements InvitationPhonePort {
  sendInvitationPhone(message: InvitationMessage): Promise<SubmissionResult> {
    const instruction = message.locale === "fr"
      ? `Ouvrez votre invitation EDaya : ${message.inviteUrl} (valable jusqu’au ${message.expiresAt}).`
      : `Open your EDaya invitation: ${message.inviteUrl} (valid until ${message.expiresAt}).`;
    const copy = message.body.replaceAll("{{inviteUrl}}", message.inviteUrl);

    return this.submit(message.destination, [message.schoolName, copy.trim(), instruction].filter(Boolean).join(" · "), message.attemptId);
  }
}
export class SmsBusinessPhone extends SmsDelivery implements BusinessPhonePort {
  sendBusinessPhone(message: BusinessMessage): Promise<SubmissionResult> { return this.submit(message.destination, message.body, message.attemptId); }
}
