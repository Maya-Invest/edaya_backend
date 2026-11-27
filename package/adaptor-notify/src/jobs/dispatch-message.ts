import type { BusinessMessage, InvitationMessage } from "@edaya/core";
import { AccountInvitationKind } from "@edaya/core";
import type { NotifyJobRow } from "../store/types";

export type DeliveryMetadata = Record<string, string> & Partial<Record<
  "templateVariables" | "phoneMethod" | "locale" | "schoolName" | "inviteeName" | "actorKind" | "expiresAt" | "encryptedToken",
  string
>>;

export function businessMessage(job: NotifyJobRow, metadata: DeliveryMetadata | undefined, destination: string, attemptId: string, locale: "fr" | "en"): BusinessMessage {
  const variables: Record<string, string> = metadata?.templateVariables ? JSON.parse(metadata.templateVariables) : {};
  return { deliveryId: job.delivery_id, attemptId, destination, locale, variables, eventKey: job.event_key, subject: job.title, body: job.body };
}
export function invitationMessage(openToken: ((id: string, envelope: string) => string) | undefined, webappOrigin: string | undefined, job: NotifyJobRow, metadata: DeliveryMetadata | undefined, destination: string, attemptId: string): InvitationMessage {
  const actorKind = Object.values(AccountInvitationKind).find(kind => kind === metadata?.actorKind);
  const origin = webappOrigin?.trim().replace(/\/+$/, "");
  if (!actorKind || !openToken || !origin || !metadata?.encryptedToken)
    throw new Error("INVITATION_REISSUE_REQUIRED");
  const invitationToken = openToken(job.delivery_id, metadata.encryptedToken);
  const inviteUrl = `${origin}/invite/${actorKind}/${encodeURIComponent(invitationToken)}`;
  return { invitationId: job.delivery_id, destination, attemptId, locale: metadata?.locale === "en" ? "en" : "fr", schoolName: metadata?.schoolName ?? "", inviteeName: metadata?.inviteeName ?? "", actorKind, expiresAt: metadata?.expiresAt ?? "", invitationToken, inviteUrl, subject: job.email_subject ?? job.title, body: job.email_body ?? job.body };
}
