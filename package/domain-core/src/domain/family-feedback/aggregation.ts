import type { FamilyFeedbackAnswer, FamilyFeedbackScoredValue } from './catalog'
import type { FamilyFeedbackAggregatePayload, FamilyFeedbackQuestionAggregate } from './snapshot'
import type { FamilyFeedbackTemplateQuestion } from './template'
import { FAMILY_FEEDBACK_FINAL_REMINDER_MS, FAMILY_FEEDBACK_SCORED_SUBJECT_THRESHOLD } from './catalog'

export interface FamilyFeedbackScoredRow {
  questionId: string
  value: FamilyFeedbackAnswer
  guardianSubjectId: string
}

const EMPTY_DISTRIBUTION = { 1: 0, 2: 0, 3: 0, 4: 0, 5: 0 } as const

export function aggregateFamilyFeedback(
  templateQuestions: readonly Pick<FamilyFeedbackTemplateQuestion, 'id' | 'label' | 'order'>[],
  rows: readonly FamilyFeedbackScoredRow[],
  eligibleSlotCount: number,
  completedSlotCount: number,
  themes?: string,
): FamilyFeedbackAggregatePayload {
  const orderedQuestions = [...templateQuestions].sort((a, b) => a.order - b.order)
  const questions = orderedQuestions.map(question => aggregateQuestion(rows, question.id, question.label))
  const overallSuppressed = questions.some(question => question.suppressed)
  return {
    eligibleSlotCount,
    completedSlotCount,
    responseRate: eligibleSlotCount === 0 ? 0 : completedSlotCount / eligibleSlotCount,
    overallSuppressed,
    questions,
    themes,
  }
}

function aggregateQuestion(
  rows: readonly FamilyFeedbackScoredRow[],
  questionId: string,
  questionLabel: string,
): FamilyFeedbackQuestionAggregate {
  const forQuestion = rows.filter(row => row.questionId === questionId)
  const scored = forQuestion.filter(row => row.value !== 'cannot_assess') as Array<FamilyFeedbackScoredRow & { value: FamilyFeedbackScoredValue }>
  const subjects = new Set(scored.map(row => row.guardianSubjectId))
  const suppressed = subjects.size < FAMILY_FEEDBACK_SCORED_SUBJECT_THRESHOLD
  const distribution = { ...EMPTY_DISTRIBUTION }
  if (!suppressed) {
    for (const row of scored)
      distribution[row.value] += 1
  }
  return {
    questionId,
    questionLabel,
    suppressed,
    nScored: suppressed ? 0 : scored.length,
    nCannotAssess: suppressed ? 0 : forQuestion.length - scored.length,
    distribution,
  }
}

export function familyFeedbackReminderTimes(openedAt: Date, closesAt: Date): ReadonlyArray<{ kind: 'mid' | 'final', at: Date }> {
  const opened = openedAt.getTime()
  const closes = closesAt.getTime()
  if (!(closes > opened))
    return []
  const mid = new Date(opened + (closes - opened) / 2)
  const final = new Date(closes - FAMILY_FEEDBACK_FINAL_REMINDER_MS)
  const times: Array<{ kind: 'mid' | 'final', at: Date }> = []
  if (mid.getTime() > opened && mid.getTime() < closes)
    times.push({ kind: 'mid', at: mid })
  if (final.getTime() > opened && final.getTime() < closes) {
    const midTime = times[0]?.at.getTime()
    if (midTime === undefined || Math.abs(final.getTime() - midTime) > 60_000)
      times.push({ kind: 'final', at: final })
  }
  return times
}
