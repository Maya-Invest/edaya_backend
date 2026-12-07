import type { FamilyFeedbackContext } from './context'
import type { ArchiveFamilyFeedbackTemplateInput, CreateFamilyFeedbackTemplateInput, FamilyFeedbackTemplateProjection, UpdateFamilyFeedbackTemplateInput } from './types'

import {
  FAMILY_FEEDBACK_FAILURES,
  FamilyFeedbackCampaignStatus,
  FamilyFeedbackTemplate,
} from '@edaya/core'
import {
  assertFamilyFeedbackManage,
  assertFamilyFeedbackRead,
} from './access'
import { fail, projectTemplate, templateLock } from './context'

export async function createFamilyFeedbackTemplate(ctx: FamilyFeedbackContext, input: CreateFamilyFeedbackTemplateInput): Promise<FamilyFeedbackTemplateProjection> {
  const id = input.id ?? crypto.randomUUID()
  const template = await ctx.run({
    command: 'createFamilyFeedbackTemplate',
    requestId: input.requestId,
    input,
    ...templateLock(ctx.schoolId(), id),
    authorize: () => assertFamilyFeedbackManage(ctx.baseService),
    execute: async () => {
      const isDefault = input.isDefault ?? false
      if (isDefault)
        await clearDefaultTemplates(ctx, id)
      const created = new FamilyFeedbackTemplate({
        id,
        schoolId: ctx.schoolId(),
        title: input.title,
        description: input.description,
        questions: input.questions,
        allowComment: input.allowComment ?? false,
        isDefault,
      })
      await ctx.templates().save(created)
      return created
    },
    replay: async stored => ctx.requireTemplate((stored as { id: string }).id),
    persistResult: result => ({ id: result.id }),
    audit: result => [{ event: 'family-feedback-template.created', resourceType: 'family-feedback-template', resourceId: result.id }],
  })
  return projectTemplate(template)
}

export async function updateFamilyFeedbackTemplate(ctx: FamilyFeedbackContext, input: UpdateFamilyFeedbackTemplateInput): Promise<FamilyFeedbackTemplateProjection> {
  const template = await ctx.run({
    command: 'updateFamilyFeedbackTemplate',
    requestId: input.requestId,
    input,
    ...templateLock(ctx.schoolId(), input.id),
    authorize: () => assertFamilyFeedbackManage(ctx.baseService),
    execute: async () => {
      const existing = await ctx.requireTemplate(input.id)
      if (existing.isArchived)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Archived templates cannot be edited')
      if (input.isDefault === true && !existing.isDefault)
        await clearDefaultTemplates(ctx, existing.id)
      const updated = existing.copyWith({
        title: input.title ?? existing.title,
        description: input.description === null ? undefined : (input.description ?? existing.description),
        questions: input.questions ?? existing.questions,
        allowComment: input.allowComment ?? existing.allowComment,
        isDefault: input.isDefault ?? existing.isDefault,
      })
      await ctx.templates().save(updated)
      return updated
    },
    replay: async stored => ctx.requireTemplate((stored as { id: string }).id),
    persistResult: result => ({ id: result.id }),
    audit: result => [{ event: 'family-feedback-template.updated', resourceType: 'family-feedback-template', resourceId: result.id }],
  })
  return projectTemplate(template)
}

export async function archiveFamilyFeedbackTemplate(ctx: FamilyFeedbackContext, input: ArchiveFamilyFeedbackTemplateInput): Promise<FamilyFeedbackTemplateProjection> {
  const template = await ctx.run({
    command: 'archiveFamilyFeedbackTemplate',
    requestId: input.requestId,
    input,
    ...templateLock(ctx.schoolId(), input.id),
    authorize: () => assertFamilyFeedbackManage(ctx.baseService),
    execute: async () => {
      const existing = await ctx.requireTemplate(input.id)
      if (existing.isArchived)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Template is already archived')
      const linked = await ctx.campaigns().list({ templateId: existing.id })
      if (linked.some(c => c.status === FamilyFeedbackCampaignStatus.Draft || c.status === FamilyFeedbackCampaignStatus.Scheduled))
        fail(FAMILY_FEEDBACK_FAILURES.TEMPLATE_IN_USE, 'Cannot archive a template referenced by a draft or scheduled campaign')
      const archived = existing.copyWith({ archivedAt: new Date(), isDefault: false })
      await ctx.templates().save(archived)
      return archived
    },
    replay: async stored => ctx.requireTemplate((stored as { id: string }).id),
    persistResult: result => ({ id: result.id }),
    audit: result => [{ event: 'family-feedback-template.archived', resourceType: 'family-feedback-template', resourceId: result.id }],
  })
  return projectTemplate(template)
}

export async function listFamilyFeedbackTemplates(ctx: FamilyFeedbackContext, input: { includeArchived?: boolean } = {}): Promise<FamilyFeedbackTemplateProjection[]> {
  await assertFamilyFeedbackRead(ctx.baseService)
  const rows = await ctx.templates().list({})
  return rows
    .filter(row => input.includeArchived || !row.isArchived)
    .sort((a, b) => Number(b.isDefault) - Number(a.isDefault) || a.title.localeCompare(b.title) || a.id.localeCompare(b.id))
    .map(projectTemplate)
}

export async function getFamilyFeedbackTemplate(ctx: FamilyFeedbackContext, input: { id: string }): Promise<FamilyFeedbackTemplateProjection> {
  await assertFamilyFeedbackRead(ctx.baseService)
  return projectTemplate(await ctx.requireTemplate(input.id))
}

async function clearDefaultTemplates(ctx: FamilyFeedbackContext, excludeId: string): Promise<void> {
  const existing = await ctx.templates().list({ isDefault: true })
  for (const row of existing) {
    if (row.id !== excludeId && !row.isArchived)
      await ctx.templates().save(row.copyWith({ isDefault: false }))
  }
}
