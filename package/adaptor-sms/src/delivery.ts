import type { OtpMessage, OtpPhonePort } from "@edaya/account";
import type { AdapterPreview, BusinessMessage, BusinessPhonePort, InvitationMessage, InvitationPhonePort, SubmissionResult } from "@edaya/core";
import type { SmsRouterPort } from "./provider";
import { smsMessageReference } from "@edaya/core";
import { invitationSmsInstruction, otpSmsBody, smsSegments } from "@edaya/notification-templates";

function smsPreview(text: string): AdapterPreview {
  return { available: true, content: { text, sms: smsSegments(text) } };
}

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
    const body = otpSmsBody(message.locale, { code: message.code, validityMinutes: message.validityMinutes });
    return this.submit(message.destination, body, message.attemptId);
  }
}
export class SmsInvitationPhone extends SmsDelivery implements InvitationPhonePort {
  private format(message: InvitationMessage): string {
    const instruction = invitationSmsInstruction(message.locale, { inviteUrl: message.inviteUrl, expiresAt: message.expiresAt });
    const copy = message.body.replaceAll("{{inviteUrl}}", message.inviteUrl);
    return [message.schoolName, copy.trim(), instruction].filter(Boolean).join(" · ");
  }

  sendInvitationPhone(message: InvitationMessage): Promise<SubmissionResult> {
    return this.submit(message.destination, this.format(message), message.attemptId);
  }

  async previewInvitationPhone(message: InvitationMessage): Promise<AdapterPreview> {
    return smsPreview(this.format(message));
  }
}
export class SmsBusinessPhone extends SmsDelivery implements BusinessPhonePort {
  sendBusinessPhone(message: BusinessMessage): Promise<SubmissionResult> { return this.submit(message.destination, message.body, message.attemptId); }
  async previewBusinessPhone(message: BusinessMessage): Promise<AdapterPreview> { return smsPreview(message.body); }
}
