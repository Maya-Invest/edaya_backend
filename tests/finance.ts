import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>

function comparable(obj: any) {
  return JSON.parse(
    JSON.stringify(obj, (key, v) => {
      if (typeof v === 'string' && key.endsWith('At')) {
        assert.ok(Number.isFinite(Date.parse(v)), v)
        return 'timestamp'
      }
      if (key === 'chargeLabels') return [...v].sort()
      return v
    }),
  )
}
function entity(v: any) {
  const row = structuredClone(v.data)
  for (const key of [
    'amount',
    'availableBalance',
    'expectedAmount',
    'allocatedAmount',
    'waiverAmount',
    'adjustmentAmount',
    'defaultPrice',
  ]) {
    if (row[key]?.currency) {
      row.currency = row[key].currency
      row[key] = row[key].amount
    }
  }
  if (row.acceptedTerms) delete row.acceptedTerms.priceMoney
  return row
}
function same(actual: any, expected: any) {
  assert.deepEqual(comparable(actual), comparable(expected))
}
async function entities(set: any, id: string, row: any, n: number) {
  same(await set.get(id), row)
  same(await set.one({ id }), row)
  same(await set.list({ id }), [row])
  assert.equal((await set.count({ academicYearId: 'y1' })).count, n)
}
export async function verifyFinance(
  staff: Client,
  teacher: Client,
  guardian: Client,
  studentId: string,
  expected: any,
  read: () => Promise<void>,
) {
  const r = JSON.parse(
    JSON.stringify(expected)
      .replaceAll('s1', studentId)
      .replaceAll('Ben Test', studentId === 's2' ? 'Ann Test' : 'Ben Test'),
  )
  const c = staff.commands,
    q = staff.queries,
    e = staff.entities,
    h = guardian.queries
  const { scope, child, account, allocation } = r
  const catalogServiceId = r.config.id
  same(await q.getStudentFinanceSummary(child), r.empty)
  same(await h.getGuardianSettlements(child), r.blank)
  await assert.rejects(
    h.getGuardianFeesSummary({ ...child, studentId: 's3' }),
    { status: 403 },
  )
  await assert.rejects(teacher.commands.createCatalogService(r.config), {
    status: 403,
  })
  await assert.rejects(
    c.createCatalogService({ ...r.config, currency: 'EUR' }),
    { code: 'CURRENCY_MISMATCH' },
  )
  same(await c.createCatalogService(r.config), entity(r.created))
  same(await c.updateCatalogService(r.edit), entity(r.changed))
  same(
    await c.activateCatalogService({
      id: catalogServiceId,
      requestId: 'active',
    }),
    entity(r.active),
  )
  await entities(e.catalogServices, catalogServiceId, entity(r.active), 1)
  const options = await c.getAutoBillingOptions({})
  assert.equal(options.canConfigureAutomatic, r.options.canConfigureAutomatic)
  same(
    options.gradeLevels.filter((v) => v.id === 'g0'),
    r.options.gradeLevels,
  )
  same(options.placementStatuses, r.options.placementStatuses)
  same(await c.getFeeAutoBilling({ catalogServiceId }), r.runs)
  same(await c.enrollStudentInService(r.add), entity(r.enrollment))
  same(
    await c.materializeOneTimeCharge({ enrollmentId: r.add.id }),
    entity(r.charge),
  )
  same(await c.createCatalogService(r.createBooks), entity(r.books))
  same(await c.enrollStudentsInService(r.batch), r.enrollments.map(entity))
  await entities(e.studentServiceEnrollments, r.add.id, entity(r.enrollment), 3)
  same(await c.adjustStudentCharge(r.adjust), entity(r.adjusted))
  same(await c.waiveStudentCharge(r.waive), entity(r.waived))
  await entities(e.studentCharges, r.add.id, entity(r.waived), 3)
  same(await q.getStudentFinanceSummary(child), r.initial)
  assert.equal(await q.getStudentAccountStatement(child), null)
  await assert.rejects(guardian.commands.recordPayment(r.pay), { status: 403 })
  const [first, retry] = await Promise.all([
    c.recordPayment(r.pay),
    c.recordPayment(r.pay),
  ])
  same(first, entity(r.payment))
  await entities(
    e.studentYearAccounts,
    account.accountId,
    entity(r.yearAccount),
    1,
  )
  await assert.rejects(teacher.entities.studentYearAccounts.list(child), {
    status: 403,
  })
  assert.deepEqual(retry, first)
  await assert.rejects(c.recordPayment({ ...r.pay, id: 'duplicate' }), {
    code: 'PAYMENT_REFERENCE_DUPLICATE',
  })
  same(await q.previewAccountAllocation({ ...account, allocation }), r.preview)
  const apply = { id: 'apply', ...account, allocation }
  same(await c.allocateAccountBalance(apply), r.applied)
  same(await c.recordPayment(r.second), entity(r.bank))
  same(await c.allocateAccountBalance(apply), r.applied)
  await entities(e.payments, r.second.id, entity(r.bank), 2)
  same(await q.getStudentFinanceSummary(child), r.summary)
  same(await h.getGuardianFeesSummary(child), r.familySummary)
  const page = await h.getGuardianSettlements({ ...child, limit: 1 })
  same(page, r.settlements)
  const older = await h.getGuardianSettlements({
    ...child,
    cursor: page.nextPaymentCursor!,
  })
  assert.deepEqual(
    older.payments.map((v) => v.id),
    ['cash'],
  )
  assert.deepEqual(older.charges, [])
  const rest = await h.getGuardianSettlements({
    ...child,
    cursor: page.nextChargeCursor!,
  })
  assert.deepEqual(
    rest.charges.map((v) => v.id),
    ['tuition'],
  )
  assert.deepEqual(rest.payments, [])
  same(
    await h.getGuardianPaymentDetail({ ...child, paymentId: r.second.id }),
    r.detail,
  )
  await read()
  const related = await h.getRelatedFamilyFinanceOverview({
    academicYearId: 'y1',
  })
  same(
    related.students.find((v) => v.studentId === studentId),
    r.summary,
  )
  const history = await q.getPaymentSettlementHistory(account)
  const byCharge = (rows: any[]) =>
    rows.map(({ id, ...row }) => row).sort((a, b) => a.amount - b.amount)
  same(
    { ...history, allocations: byCharge(history.allocations) },
    { ...r.history, allocations: byCharge(r.history.allocations) },
  )
  const statement = await q.getAccountStatement(account)
  same(await q.getStudentAccountStatement(child), statement)
  assert.equal(statement.entrySum, r.statement.entrySum)
  assert.deepEqual(
    statement.entries.map((v) => v.resultingAvailableBalance),
    r.statement.entries.map(
      (v: any) => v.data.resultingAvailableBalance.amount,
    ),
  )
  same(await q.getFinanceOverview(scope), r.overview)
  same(await q.getFeeFinanceOverview({ ...scope, feeId: 'fees' }), r.fee)
  same(await q.getFinanceBillingPage({ ...scope, studentId }), r.billing)
  same(await q.getFinancePaymentsPage({ ...scope, studentId }), r.payments)
  same(
    await q.getFinanceBillingDetail({ ...scope, chargeId: 'tuition' }),
    r.billingDetail,
  )
  same(await q.getFinanceReconciliation(scope), r.reconciliation)
  same(await q.reconcileSchoolFinance(scope), r.reconciliation)
  assert.equal((await q.reconcileStudentYearAccount(account)).balanced, true)
  same(await q.listOpenDueCharges(scope), r.due)
  const dateOnly = (result: any) => ({
    ...result,
    charges: result.charges.map((v: any) => ({
      ...v,
      dueDate: v.dueDate?.slice(0, 10),
    })),
  })
  same(dateOnly(await q.getSchoolFinanceAging(scope)), dateOnly(r.aging))
  await assert.rejects(c.reversePayment({ paymentId: r.second.id }), {
    code: 'PAYMENT_REVERSAL_INSUFFICIENT_FUNDS',
  })
  await assert.rejects(c.cancelStudentCharge(r.cancel), {
    code: 'CHARGE_HAS_ACTIVE_ALLOCATIONS',
  })
  const manual = history.allocations.find((v) => !v.causedByPaymentId)!
  const undone = await c.reverseAllocation({ allocationId: manual.id })
  assert.equal(undone.kind, 'reverse')
  assert.equal(undone.amount, r.reversedAllocation.data.amount.amount)
  const reverse = {
    paymentId: r.second.id,
    reverseAllocationIds: history.allocations
      .filter((v) => v.causedByPaymentId === r.second.id)
      .map((v) => v.id),
  }
  same(await c.reversePayment(reverse), entity(r.reversed))
  same(await c.refundAvailableBalance(r.refund), entity(r.refunded))
  same(await c.cancelStudentCharge(r.cancel), entity(r.cancelled))
  same(
    await c.cancelServiceEnrollment({
      enrollmentId: r.cancel.chargeId,
      reason: r.cancel.reason,
    }),
    entity(r.withdrawn),
  )
  same(
    await c.archiveCatalogService({ id: 'materials', requestId: 'archive' }),
    entity(r.archived),
  )
  same(await h.getGuardianSettlements(child), r.latest)
  const final = await q.getAccountStatement(account)
  assert.equal(final.projectedAvailable, r.final.projectedAvailable)
  assert.equal(final.entrySum, r.final.entrySum)
  assert.deepEqual(
    final.entries.map((v) => v.sourceKind),
    r.final.entries.map((v: any) => v.data.sourceKind),
  )
  assert.equal((await q.getFinanceReconciliation(scope)).balanced, true)
  const reference = { ...scope, referenceDate: '2026-12-25' }
  const dashboard = await q.getSchoolOverview(reference)
  assert.equal(dashboard.kpis.overdueFeeAmount, 501)
  assert.equal(dashboard.classRiskRows[0].overdueFeeCount, 1)
  await c.cancelStudentCharge({
    requestId: 'clear',
    chargeId: 'tuition',
    reason: 'Return the class to its original state',
  })
  assert.equal(
    (await q.getSchoolOverview(reference)).classRiskRows[0].overdueFeeCount,
    0,
  )
  await automaticBilling(staff, studentId)
  console.log(
    'PASS Staff and Guardian fee schedules, payments, independent cursors, allocations, reversals and reconciliation',
  )
}
async function automaticBilling(staff: Client, studentId: string) {
  const c = staff.commands
  const id = 'quarterly'
  const fee = { catalogServiceId: id }
  // Each of the first three installments rounds to one unit. The last installment
  // cannot be negative, so the first attempt has to roll back.
  await c.createCatalogService({
    id,
    academicYearId: 'y1',
    name: 'Materials',
    currency: 'USD',
    defaultPrice: 2,
    status: 'active',
    autoBilling: {
      mode: 'matching',
      gradeLevelIds: ['g0'],
      placementStatusIds: null,
    },
    billingTerms: {
      kind: 'one_time',
      installments: ['A', 'B', 'C', 'D'].map((label) => ({
        label,
        percentage: 25,
      })),
    },
  })
  async function waitUntil(status: string, count: number) {
    for (let i = 0; i < 120; i++) {
      const { runs } = await c.getFeeAutoBilling(fee)
      if (runs.length === count && runs.every((row) => row.status === status))
        return runs
      await Bun.sleep(100)
    }
    throw new Error(
      'billing timeout ' + JSON.stringify(await c.getFeeAutoBilling(fee)),
    )
  }
  const [failed] = await waitUntil('failed', 1)
  assert.equal(failed.failureCode, 'AUTO_BILLING_FAILED')
  assert.equal(
    (await staff.entities.studentServiceEnrollments.count(fee)).count,
    0,
  )
  await c.updateCatalogService({ id, requestId: 'fix', defaultPrice: 4 })
  const retry = { runId: failed.id, requestId: 'resume' }
  assert.deepEqual(await c.retryAutoBilling(retry), { id: failed.id })
  const runs = await waitUntil('completed', 2)
  assert.equal(
    runs.reduce((n, r) => n + r.createdCount, 0),
    1,
  )
  assert.equal(
    runs.reduce((n, r) => n + r.skippedCount, 0),
    1,
  )
  assert.deepEqual(await c.retryAutoBilling(retry), { id: failed.id })
  await assert.rejects(c.retryAutoBilling({ ...retry, requestId: 'again' }), {
    code: 'AUTO_BILLING_NOT_FAILED',
  })
  const [row] = await staff.entities.studentServiceEnrollments.list(fee)
  assert.equal(row.source, 'automatic')
  assert.equal(row.studentId, studentId)
  assert.ok(row.automation?.runId)
  assert.equal(
    (await staff.entities.studentCharges.get(row.id)).expectedAmount,
    4,
  )
  await c.archiveCatalogService({ id, requestId: 'archive-quarterly' })
}
