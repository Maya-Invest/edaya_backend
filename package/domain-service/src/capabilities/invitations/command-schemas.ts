import { AccountInvitationContactChannel, AccountInvitationKind } from '@edaya/core'
import { z } from 'zod'
import { field } from '../shared/command-schema-fields'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const sendAccountInvitationInputSchema = z.object({
  kind: field.enumValue(AccountInvitationKind),
  targetId: field.id(),
  locale: z.enum(['fr', 'en']).optional(),
  phoneMethod: z.enum(['sms', 'whatsapp']).optional(),
  contactChannel: field.enumValue(AccountInvitationContactChannel).optional(),
  contactValue: z.string().trim().min(1),
})

export const resendAccountInvitationInputSchema = z.object({
  locale: z.enum(['fr', 'en']).optional(),
  phoneMethod: z.enum(['sms', 'whatsapp']).optional(),
  contactChannel: field.enumValue(AccountInvitationContactChannel).optional(),
  contactValue: field.optionalString(),
  invitationId: field.id(),
})

export const revokeAccountInvitationInputSchema = z.object({
  invitationId: field.id(),
})
