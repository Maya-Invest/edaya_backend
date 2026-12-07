import { CronExpressionParser } from 'cron-parser'

const CRON_TIMEZONE = 'UTC'

/** Operator schedules use deterministic, five-field UTC cron expressions. */
export function validateJobCron(value: string): string {
  const expression = value.trim().replace(/\s+/g, ' ')
  if (expression.split(' ').length !== 5 || !/^[a-z0-9*,/#? -]+$/i.test(expression) || /(?:^|[ ,])H(?:$|[ ,/(-])/i.test(expression))
    throw new Error('Expected a deterministic five-field UTC cron expression')
  computeNextRunAt(expression, new Date())
  return expression
}

/** Returns the next scheduled run strictly after `after`. */
export function computeNextRunAt(cronExpression: string, after: Date): Date {
  const interval = CronExpressionParser.parse(cronExpression, {
    currentDate: after,
    tz: CRON_TIMEZONE,
  })

  return interval.next().toDate()
}
