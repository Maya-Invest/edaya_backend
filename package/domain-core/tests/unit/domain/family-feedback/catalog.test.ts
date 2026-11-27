import {
  createDefaultFamilyFeedbackTemplate,
  defaultFamilyFeedbackTemplateQuestions,
  familyFeedbackQuestionnaireCopy,
  validateFamilyFeedbackAnswersForQuestions,
} from '@edaya/core'
import { describe, expect, test } from 'bun:test'

describe('family-feedback template catalog and copy', () => {
  test('provides four default questions and scale labels in both locales', () => {
    const frCopy = familyFeedbackQuestionnaireCopy('fr')
    const enCopy = familyFeedbackQuestionnaireCopy('en')
    const template = createDefaultFamilyFeedbackTemplate('sch-1')

    expect(template.questions.map(q => q.id)).toEqual(['communication', 'clarity', 'support', 'student_experience'])
    expect(template.allowComment).toBe(false)
    expect(template.isDefault).toBe(true)
    expect(defaultFamilyFeedbackTemplateQuestions('en')).toHaveLength(4)
    expect(frCopy.scaleLabels.cannot_assess).toBe('Je ne peux pas évaluer')
    expect(enCopy.scaleLabels[5]).toBe('Very satisfied')
    expect(enCopy.confidentialityNotice).toContain('not anonymous')
  })

  test('validates answers strictly against template question IDs', () => {
    const questions = [
      { id: 'q1', label: 'Question 1', order: 1 },
      { id: 'q2', label: 'Question 2', order: 2 },
    ]
    expect(validateFamilyFeedbackAnswersForQuestions({ q1: 5, q2: 'cannot_assess' }, questions)).toEqual({
      q1: 5,
      q2: 'cannot_assess',
    })
    expect(validateFamilyFeedbackAnswersForQuestions({ q1: 5 }, questions)).toBeNull()
    expect(validateFamilyFeedbackAnswersForQuestions({ q1: 5, q2: 4, extra: 3 }, questions)).toBeNull()
    expect(validateFamilyFeedbackAnswersForQuestions({ q1: 6, q2: 4 }, questions)).toBeNull()
  })
})
