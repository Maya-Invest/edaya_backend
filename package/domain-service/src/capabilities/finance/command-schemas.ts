import { PaymentMethod } from '@edaya/core'
import { z } from 'zod'
import { field } from '../shared/command-schema-fields'
import { optionalCommandText } from '../shared/command-schemas'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const catalogServiceIdInputSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  id: field.id(),
})

export const enrollStudentInServiceInputSchema = z.object({
  id: field.id(),
  studentId: field.id(),
  catalogServiceId: field.id(),
  priceOverride: field.optionalNumber(),
  dueDate: field.optionalDate(),
})

export const enrollStudentsInServiceInputSchema = z.object({
  id: field.id(),
  catalogServiceId: field.id(),
  studentIds: z.array(field.id()).min(1).max(100),
  priceOverride: field.optionalNumber(),
  dueDate: field.optionalDate(),
})

export const cancelServiceEnrollmentInputSchema = z.object({
  enrollmentId: field.id(),
  reason: field.text(),
})

export const materializeOneTimeChargeInputSchema = z.object({
  enrollmentId: field.id(),
})

export const adjustStudentChargeInputSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  chargeId: field.id(),
  adjustmentAmount: field.positiveNumber(),
  reason: field.text(),
})

export const waiveStudentChargeInputSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  chargeId: field.id(),
  reason: field.text(),
  waiverAmount: field.optionalNumber(),
})

export const cancelStudentChargeInputSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  chargeId: field.id(),
  reason: field.text(),
})

export const reversePaymentInputSchema = z.object({
  paymentId: field.id(),
  reverseAllocationIds: z.array(field.id()).optional(),
})

export const reverseAllocationInputSchema = z.object({
  allocationId: field.id(),
})

export const refundAvailableBalanceInputSchema = z.object({
  id: field.id(),
  accountId: field.id(),
  amount: field.positiveNumber(),
  paymentDate: field.date(),
  method: field.enumValue(PaymentMethod),
  reference: optionalCommandText(),
  notes: optionalCommandText(),
})

export const getFeeAutoBillingInputSchema = z.object({ catalogServiceId: field.id() })

export const retryAutoBillingInputSchema = z.object({ runId: field.id(), requestId: z.string().trim().min(1).max(200) })
