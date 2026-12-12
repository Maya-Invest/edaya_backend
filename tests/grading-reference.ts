import { dispatchGradingRecalculation } from '../../edaya_backend/package/domain-service/src/capabilities/academics/durable-grading'
import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import {
  scope,
  metadata,
  base,
  high,
  apply,
  retry,
  group,
  threshold,
} from './grading-data'
export async function gradingReference(
  f: Awaited<ReturnType<typeof createCurriculumTestApp>>,
) {
  const api = f.app.assessmentsWorkflow
  const r = f.schoolRepositories
  const initial = await f.app.getReportConfiguration(scope)
  const empty = (await api.configureGradeScale(metadata)).data
  const low = (await api.configureGradeScale(base)).data
  const full = (await api.configureGradeScale(high)).data
  const queued = (await api.configureGrading(apply)).data
  const restarted = (await api.retryGrading(retry)).data
  const configured = await api.configureReportModules(group)
  const passing = await api.configureReportSettings(threshold)
  for (let i = 0; i < 20; i++) {
    await dispatchGradingRecalculation(f.application)
    const current = (await r.gradeLevels.findById('g0'))!
    if (current.gradingPolicyFor('y1')?.status === 'completed') {
      const score = (await r.assessmentResults.findById('score'))!.data
      return {
        initial,
        empty,
        low,
        full,
        queued,
        restarted,
        configured,
        passing,
        score,
        current: current.data,
      }
    }
  }
  throw new Error('Reference grading did not finish')
}
