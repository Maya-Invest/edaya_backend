import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { createGuardianActorMetadata } from '../../edaya_backend/package/domain-authorization/src/index'
import { Student } from '../../edaya_backend/package/domain-core/src/index'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function financeReference(f: Fixture) {
  const studentId = 's1',
    schoolId = 'eden',
    academicYearId = 'y1',
    scope = { schoolId, academicYearId },
    child = { studentId, academicYearId }
  const guardian = f.forActor(
    createGuardianActorMetadata({
      ...scope,
      guardianId: 'guardian-id',
      subjectId: 'family',
      requestId: 'payments',
      authenticatedAt: new Date(),
    }),
  )
  await f.schoolRepositories.students.save(
    new Student({
      id: 's3',
      schoolId,
      firstName: 'Unrelated',
      lastName: 'Test',
    }),
  )
  const api = f.app.financeWorkflow
  const empty = await api.getStudentFinanceSummary(child)
  const blank = await guardian.getGuardianSettlements(child)
  const config = {
    id: 'fees',
    academicYearId,
    name: 'Tuition fees',
    category: 'tuition',
    description: 'Yearly tuition',
    defaultPrice: 1001,
    currency: 'USD',
    billingTerms: {
      kind: 'one_time',
      installments: [
        { label: 'First', percentage: 50, dueDate: new Date('2026-09-01') },
        { label: 'Second', percentage: 50, dueDate: new Date('2027-05-01') },
      ],
    },
  } as const
  const created = await api.createCatalogService(config as any)
  const edit = {
    id: config.id,
    requestId: 'edit',
    description: null,
    name: 'Annual tuition',
  }
  const changed = await api.updateCatalogService(edit)
  const active = await api.activateCatalogService({
    id: config.id,
    requestId: 'active',
  })
  const options = await api.getAutoBillingOptions()
  const runs = await api.getFeeAutoBilling({ catalogServiceId: config.id })
  const add = { id: 'tuition', studentId, catalogServiceId: config.id }
  const enrollment = await api.enrollStudentInService(add)
  const charge = await api.materializeOneTimeCharge({ enrollmentId: add.id })
  const createBooks = {
    id: 'materials',
    academicYearId,
    name: 'Books',
    category: 'materials',
    defaultPrice: 100,
    currency: 'USD',
    status: 'active',
    billingTerms: {
      kind: 'one_time',
      installments: [],
      singleDueDate: new Date('2027-03-05'),
    },
  }
  const books = await api.createCatalogService(createBooks as any)
  const batch = {
    id: 'books',
    catalogServiceId: createBooks.id,
    studentIds: [studentId, 's3'],
    priceOverride: 120,
  }
  const enrollments = await api.enrollStudentsInService(batch)
  const adjust = {
    requestId: 'discount',
    chargeId: add.id,
    adjustmentAmount: 101,
    reason: 'Discount',
  }
  const adjusted = await api.adjustStudentCharge(adjust)
  const waive = {
    requestId: 'waive',
    chargeId: add.id,
    reason: 'Scholarship',
    waiverAmount: 50,
  }
  const waived = await api.waiveStudentCharge(waive)
  const initial = await api.getStudentFinanceSummary(child)
  const date = new Date('2026-11-01T10:30:00Z')
  const pay = {
    ...child,
    id: 'cash',
    method: 'cash',
    paymentDate: date,
    amount: 300,
    reference: 'RC001',
    notes: 'First receipt',
  }
  const payment = await api.recordPayment(pay as any)
  const accountId = payment.accountId
  const yearAccount =
    await f.schoolRepositories.studentYearAccounts.findById(accountId)
  const account = { accountId }
  const allocation = {
    mode: 'targeted' as const,
    targets: [{ chargeId: add.id, amount: 250 }],
  }
  const preview = await api.previewAccountAllocation({ ...account, allocation })
  const applied = await api.allocateAccountBalance({
    ...account,
    allocation,
    id: 'apply',
  })
  const second = {
    id: 'bank',
    ...account,
    paymentDate: new Date('2026-11-02T10:30:00Z'),
    method: 'bank_transfer',
    amount: 200,
    allocation: { mode: 'fifo' },
  }
  const bank = await api.recordPayment(second as any)
  const summary = await api.getStudentFinanceSummary(child)
  const familySummary = await guardian.getGuardianFeesSummary(child)
  const settlements = await guardian.getGuardianSettlements({
    ...child,
    limit: 1,
  })
  const detail = await guardian.getGuardianPaymentDetail({
    ...child,
    paymentId: bank.id,
  })
  const history = await api.getPaymentSettlementHistory(account)
  const statement = await api.getStudentAccountStatement(child)
  const aging = await api.getSchoolFinanceAging(scope)
  const overview = await api.getFinanceOverview(scope)
  const fee = await api.getFeeFinanceOverview({ ...scope, feeId: 'fees' })
  const billing = await api.getFinanceBillingPage({
    ...scope,
    studentId,
    offset: 0,
    limit: 20,
  })
  const payments = await api.getFinancePaymentsPage({
    ...scope,
    studentId,
    offset: 0,
    limit: 20,
  })
  const billingDetail = await api.getFinanceBillingDetail({
    ...scope,
    chargeId: add.id,
  })
  const reconciliation = await api.getFinanceReconciliation(scope)
  const due = await api.listOpenDueCharges(scope)
  const manual = history.allocations.find((a) => !a.causedByPaymentId)!
  const reversedAllocation = await api.reverseAllocation({
    allocationId: manual.id,
  })
  const reverse = {
    paymentId: bank.id,
    reverseAllocationIds: history.allocations
      .filter((a) => a.causedByPaymentId === bank.id)
      .map((a) => a.id),
  }
  const reversed = await api.reversePayment(reverse)
  const refund = {
    ...account,
    id: 'refund',
    method: 'cash',
    paymentDate: new Date('2026-11-03T10:30:00Z'),
    amount: 100,
  }
  const refunded = await api.refundAvailableBalance(refund as any)
  const cancel = {
    requestId: 'cancel',
    chargeId: 'books:s1',
    reason: 'Duplicate',
  }
  const cancelled = await api.cancelStudentCharge(cancel)
  const withdrawn = await api.cancelServiceEnrollment({
    enrollmentId: cancel.chargeId,
    reason: cancel.reason,
  })
  const archived = await api.archiveCatalogService({
    id: 'materials',
    requestId: 'archive',
  })
  const final = await api.getStudentAccountStatement(child)
  const latest = await guardian.getGuardianSettlements(child)
  return {
    child,
    scope,
    empty,
    blank,
    config,
    created,
    edit,
    changed,
    active,
    options,
    runs,
    add,
    enrollment,
    charge,
    createBooks,
    books,
    batch,
    enrollments,
    adjust,
    adjusted,
    waive,
    waived,
    initial,
    account,
    yearAccount,
    pay,
    payment,
    allocation,
    preview,
    applied,
    second,
    bank,
    summary,
    familySummary,
    settlements,
    detail,
    history,
    statement,
    aging,
    overview,
    fee,
    billing,
    payments,
    billingDetail,
    reconciliation,
    due,
    reversedAllocation,
    reverse,
    reversed,
    refund,
    refunded,
    cancel,
    cancelled,
    withdrawn,
    archived,
    final,
    latest,
  }
}
