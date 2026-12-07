import type { DependencyModule } from '@/http/dependency-injection'
import type { AppBindings } from '@/http/types'
import { HTTPException } from 'hono/http-exception'

/** Runs after actor selection, before any school handler or private-file grant. */
export const schoolPolicyDependency: DependencyModule<AppBindings> = {
  name: 'schoolPolicy',
  async resolve(c) {
    const actor = c.var.actor
    if (!actor || actor.kind === 'platform' || !c.var.schoolApp.repositories.administration)
      return
    const policy = await c.var.schoolApp.administrationPolicy.school(actor.schoolId)
    // Availability is bound to the authenticated actor's school and contains no business data.
    // S2S consumers must be able to learn that a school has been suspended.
    if (policy.active || c.req.path === '/core/authorization/profiles' || c.req.path === '/core/school-administration/capabilities')
      return
    // The support handlers independently restrict this surface to the current owner.
    const supportPaths = ['/core/school-administration/support/list', '/core/school-administration/support/create', '/core/school-administration/support/reply', '/core/school-administration/support/context', '/core/school-administration/support/grants', '/core/school-administration/support/decide-access']
    if (actor.kind === 'staff' && actor.accountKind === 'human' && supportPaths.includes(c.req.path)
      && (await c.var.schoolApp.repositories.schools.findById(actor.schoolId))?.ownerSubjectId === actor.subjectId) {
      return
    }
    throw new HTTPException(403, { res: Response.json({ code: 'SCHOOL_SUSPENDED', message: 'School access is suspended' }, { status: 403 }) })
  },
}
