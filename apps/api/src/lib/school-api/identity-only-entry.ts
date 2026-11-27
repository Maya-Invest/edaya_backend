import type { ActorMetadata } from "@edaya/authorization";
import type { AccountInvitation } from "@edaya/core";
import type { SchoolService } from "@edaya/service";
import type { IdentityClient } from "../../identity/server/index";
import type { ApiSchoolApplication } from "./application";
import { createSystemActorMetadata } from "@edaya/authorization";
import { AccountInvitationContactChannel, AccountInvitationKind, BusinessRuleViolationError } from "@edaya/core";
import { normalizeInvitationEmail } from "@edaya/service";
import { randomUUID } from "node:crypto";
import { resolveAuthenticatedSession } from "@/http/dependencies/session-actor";

type InvitationAcceptance = Awaited<ReturnType<SchoolService["accountInvitationWorkflow"]["acceptAccountInvitationById"]>>;

/** Request-local capabilities before school-profile linkage. No school service or authority is exposed. */
export interface IdentityOnlyEntry {
  listMyInvitations: () => Promise<AccountInvitation[]>;
  acceptInvitationById: (invitationId: string) => Promise<InvitationAcceptance | null>;
}

export async function admitIdentityOnlyEntry(input: {
  headers: Headers;
  identityClient: IdentityClient;
  schoolApp: ApiSchoolApplication;
  selectedActor: ActorMetadata | null;
}): Promise<IdentityOnlyEntry | null> {
  const resolved = await resolveAuthenticatedSession(input.headers, input.identityClient);
  if (!resolved)
    return null;
  const session = resolved;
  const requestId = randomUUID();
  const { schoolApp, selectedActor } = input;

  async function verifiedIdentifiers() {
    const contact = await input.identityClient.directory.resolveBySubjectId(session.user.id);
    return contact?.identifiers ?? [];
  }

  async function matchingContact(invitation: AccountInvitation): Promise<string | undefined> {
    const kind = invitation.contactChannel === AccountInvitationContactChannel.Email ? "email" : "phone";
    const target = kind === "email" ? normalizeInvitationEmail(invitation.contactValue) : invitation.contactValue.trim().replace(/[ ().-]/g, "");
    return (await verifiedIdentifiers()).find(i => i.kind === kind && (kind === "email" ? normalizeInvitationEmail(i.value) : i.value) === target)?.value;
  }

  function invitationAcceptanceService(invitation: AccountInvitation) {
    if (selectedActor && actorBlocksInvitationAcceptance(selectedActor, invitation)) {
      throw new BusinessRuleViolationError("SUBJECT_ALREADY_LINKED", "This account is already linked to a school actor");
    }
    // The credential's persisted record selects the school; request headers never do.
    // The existing workflow rechecks token/contact/lifecycle and writes inside its transaction.
    return schoolApp.forActor(createSystemActorMetadata({
      schoolId: invitation.schoolId,
      systemId: "account-invitation-public",
      requestId,
      reason: "public-invitation-accept",
    }));
  }

  return Object.freeze({
    async listMyInvitations() {
      const identifiers = await verifiedIdentifiers();
      const groups = await Promise.all(identifiers.map(i => schoolApp.repositories.accountInvitations.findPendingByContact({
        contactChannel: i.kind === "email" ? AccountInvitationContactChannel.Email : AccountInvitationContactChannel.Phone,
        contactValue: i.value,
        kind: AccountInvitationKind.Guardian,
      })));
      return [...new Map(groups.flat().map(invitation => [invitation.id, invitation])).values()];
    },
    async acceptInvitationById(invitationId: string) {
      const invitation = await schoolApp.repositories.accountInvitations.findById(invitationId);
      if (!invitation || invitation.kind !== AccountInvitationKind.Guardian)
        return null;
      const contactValue = await matchingContact(invitation);
      if (!contactValue)
        return null;
      return invitationAcceptanceService(invitation).accountInvitationWorkflow.acceptAccountInvitationById({
        invitationId: invitation.id,
        subjectId: session.user.id,
        contactValue,
      });
    },
  });
}

function actorBlocksInvitationAcceptance(actor: ActorMetadata, invitation: AccountInvitation): boolean {
  if (!("schoolId" in actor) || actor.schoolId !== invitation.schoolId)
    return false;
  return actor.kind !== "guardian" || actor.guardianId !== invitation.targetId;
}
