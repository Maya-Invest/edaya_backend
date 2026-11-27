import { expect, test } from "bun:test";
import { FcmBusinessPush, FcmRejection } from "../src";

test("push submits one installation token and preserves definitive and ambiguous outcomes", async () => {
  const message = { destination: "device-a", deliveryId: "inbox", attemptId: "push-a", locale: "fr" as const, eventKey: "attendance.recorded", variables: {}, subject: "Présence", body: "Présent" };
  const push = new FcmBusinessPush({ async send(input) {
    expect(input.token).toBe("device-a");
    const { deliveryId } = input.data;
    expect(deliveryId).toBe("inbox");
    return { providerMessageId: "fcm-a" };
  } });
  expect(await push.sendBusinessPush(message)).toEqual({ status: "accepted", providerMessageId: "fcm-a" });
  for (const [error, status] of [[new FcmRejection("FCM_TOKEN_UNREGISTERED", false), "rejected"], [new Error("timeout"), "uncertain"]] as const) {
    expect((await new FcmBusinessPush({ async send() {
      throw error;
    } }).sendBusinessPush(message)).status).toBe(status);
  }
});
