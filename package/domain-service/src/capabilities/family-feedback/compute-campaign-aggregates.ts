import type {
  BaseRepositoryInterface,
  FamilyFeedbackAnswer,
  FamilyFeedbackResponse,
  FamilyFeedbackScoredRow,
  FamilyFeedbackSlot,
  FamilyFeedbackTarget,
  FamilyFeedbackTemplateSnapshot,
  Guardian,
} from '@edaya/core'
import {
  aggregateFamilyFeedback,
  FAMILY_FEEDBACK_CANNOT_ASSESS,
  FAMILY_FEEDBACK_SCORED_VALUES,
} from '@edaya/core'
import { loadInBatches } from '../shared/bounded-reads'

/** Callers supply already school-scoped repositories after campaign authorization. */
export async function computeTargetAggregates(repositories: {
  slots: Pick<BaseRepositoryInterface<FamilyFeedbackSlot>, 'list'>
  responses: Pick<BaseRepositoryInterface<FamilyFeedbackResponse>, 'list'>
  guardians: Pick<BaseRepositoryInterface<Guardian>, 'findByIds'>
}, target: FamilyFeedbackTarget, templateSnapshot: FamilyFeedbackTemplateSnapshot) {
  const [slots, responses] = await Promise.all([
    repositories.slots.list({ campaignId: target.campaignId, targetId: target.id }),
    repositories.responses.list({ campaignId: target.campaignId, targetId: target.id }),
  ])
  const bySlot = new Map(slots.map(row => [row.id, row]))
  const guardians = await loadInBatches(
    slots.flatMap(row => row.completingGuardianId ? [row.completingGuardianId] : []),
    ids => repositories.guardians.findByIds(ids),
  )
  const subjects = new Map(guardians.map(row => [row.id, row.subjectId]))
  const rows: FamilyFeedbackScoredRow[] = []
  for (const response of responses) {
    const guardianId = bySlot.get(response.slotId)?.completingGuardianId
    const subjectId = guardianId ? subjects.get(guardianId) : undefined
    if (!subjectId)
      continue
    for (const question of templateSnapshot.questions) {
      const value = response.answers[question.id]
      if (value === FAMILY_FEEDBACK_CANNOT_ASSESS || (typeof value === 'number' && (FAMILY_FEEDBACK_SCORED_VALUES as readonly number[]).includes(value)))
        rows.push({ questionId: question.id, value: value as FamilyFeedbackAnswer, guardianSubjectId: subjectId })
    }
  }
  return aggregateFamilyFeedback(
    templateSnapshot.questions,
    rows,
    slots.length,
    slots.filter(row => row.isCompleted).length,
    target.themeDraft,
  )
}
