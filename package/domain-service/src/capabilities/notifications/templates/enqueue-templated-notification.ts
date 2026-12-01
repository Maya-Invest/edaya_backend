import type { NotificationEnqueueInput } from '@edaya/core'
import type { BaseSchoolService } from '../../../services/base-school-service'
import type { NotificationTemplateKey } from './keys'
import type { NotificationVariables } from './render-enqueue-content'
import { accessRepositoriesOf } from '../../shared/repositories'
import { deliverNotificationFromEnqueueInput } from '../delivery/deliver-notification'
import { renderNotificationEnqueueContent } from './render-enqueue-content'

export type EnqueueTemplatedNotificationInput
  = Omit<NotificationEnqueueInput, 'title' | 'body' | 'emailSubject' | 'emailBody' | 'smsBody' | 'enableEmail' | 'enablePush' | 'enableSms' | 'variables' | 'localized'>
    & {
      templateKey: NotificationTemplateKey
      /** Plain values, or a function returning values formatted for one language. */
      variables: NotificationVariables
    }

export async function enqueueTemplatedNotification(
  baseService: Pick<BaseSchoolService, 'notificationGateway' | 'templateService' | 'repositories'>,
  input: EnqueueTemplatedNotificationInput,
): Promise<void> {
  const baseServiceRepositories = accessRepositoriesOf(baseService, ['accountNotificationLocales'])
  const { templateKey, variables, ...enqueueInput } = input
  const content = await renderNotificationEnqueueContent(baseService.templateService, {
    schoolId: input.schoolId,
    templateKey,
    variables,
  })

  await deliverNotificationFromEnqueueInput({
    notificationGateway: baseService.notificationGateway,
    repositories: baseServiceRepositories,
  }, {
    ...enqueueInput,
    ...content,
  })
}
