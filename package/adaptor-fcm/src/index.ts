import type { AdapterPreview, BusinessMessage, BusinessPushPort, SubmissionResult } from "@edaya/core";
import { FcmRejection } from "./transport";
import type { FcmTransport } from "./transport";

export * from "./transport";

export class FcmBusinessPush implements BusinessPushPort {
  constructor(private readonly transport: FcmTransport) {}
  async previewBusinessPush(message: BusinessMessage): Promise<AdapterPreview> {
    return { available: true, content: { title: message.subject, text: message.body } };
  }

  async sendBusinessPush(message: BusinessMessage): Promise<SubmissionResult> {
    try {
      const result = await this.transport.send({ token: message.destination, title: message.subject, body: message.body, data: { deliveryId: message.deliveryId, eventKey: message.eventKey, title: message.subject, body: message.body } });
      return { status: "accepted", providerMessageId: result.providerMessageId };
    }
    catch (error) {
      if (error instanceof FcmRejection)
        return { status: "rejected", reason: error.reason, retryable: error.retryable };
      return error instanceof Error && error.message === "FCM_TOKEN_UNREGISTERED"
        ? { status: "rejected", reason: error.message, retryable: false }
        : { status: "uncertain" };
    }
  }
}
