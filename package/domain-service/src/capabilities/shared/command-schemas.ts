import { zodDate } from '@edaya/core'
import { z } from 'zod'
import { field } from './command-schema-fields'

/** Command input pieces shared by several capabilities, and the retired finance commands kept for old clients. */

export const optionalCommandText = () => z.string().optional()

// Apply the entity creation timestamp only when the command actually writes.
// Generating it during request parsing changes the fingerprint on an HTTP retry.
export const humanCreationFields = {
  requestId: z.string().min(1).max(200),
  id: field.id().optional(),
  createdAt: zodDate().optional(),
}

export const retiredFinanceInputSchema = z.object({
  id: field.id().optional(),
}).passthrough()

export const createFeeInputSchema = retiredFinanceInputSchema

export const assignFeeToStudentInputSchema = retiredFinanceInputSchema

export const cancelPaymentInputSchema = retiredFinanceInputSchema

export const adjustStudentFeeInputSchema = retiredFinanceInputSchema

export const cancelStudentFeeInputSchema = retiredFinanceInputSchema

export const familyFeedbackAnswerInputSchema = z.union([
  z.literal(1),
  z.literal(2),
  z.literal(3),
  z.literal(4),
  z.literal(5),
  z.literal('cannot_assess'),
])

export const getAutoBillingOptionsInputSchema = z.object({})
