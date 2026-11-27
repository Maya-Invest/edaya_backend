import type { InvitationDeliveryInput, InvitationDeliveryPort } from "@edaya/core";
import { deliverInvitation, revokeInvitation } from "./operations";
import type { NotifyWriter } from "./runtime";

export function createNotifyInvitationDeliveryPort(runtime: NotifyWriter): InvitationDeliveryPort {
  return {
    emailEnabled: runtime.invitationEmailEnabled,
    phoneMethods: destination => (["sms", "whatsapp"] as const).filter((method) => {
      const adapter = runtime.invitationPhones?.[method];
      return adapter ? !destination || adapter.supports(destination) : !runtime.invitationPhones && method === "sms" && runtime.sms.implemented;
    }),
    deliver: async (input: InvitationDeliveryInput) => {
      await deliverInvitation(runtime, input);
    },
    revoke: async (invitationId: string, schoolId: string) => {
      await revokeInvitation(runtime, invitationId, schoolId);
    },
  };
}
