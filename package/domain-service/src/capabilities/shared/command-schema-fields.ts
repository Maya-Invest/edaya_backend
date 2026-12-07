import { timeOfDaySchema } from '@edaya/core'
import { z } from 'zod'

/** Field builders for command input schemas. Plain zod: the API adds the OpenAPI names. */
export const field = {
  id: () => z.string().min(1),
  uuid: () => z.string().uuid(),
  nullableUuid: () => z.string().uuid().nullable().optional(),
  optionalUuid: () => z.string().uuid().optional(),
  string: () => z.string(),
  optionalString: () => z.string().optional(),
  text: () => z.string().min(1),
  nullableText: () => z.string().nullable().optional(),
  nullableEmail: () => z.string().email().nullable().optional(),
  number: () => z.number(),
  optionalNumber: () => z.number().optional(),
  nullableNumber: () => z.number().nullable().optional(),
  boolean: () => z.boolean(),
  optionalDate: () => z.coerce.date().optional(),
  date: () => z.coerce.date(),
  nullableDate: () => z.coerce.date().nullable().optional(),
  optionalBoolean: () => z.boolean().optional(),
  positiveInt: () => z.number().int().positive(),
  nullablePositiveInt: () => z.number().int().positive().nullable().optional(),
  nullableNonNegativeInt: () => z.number().int().nonnegative().nullable().optional(),
  positiveNumber: () => z.number().positive(),
  nullablePositiveNumber: () => z.number().positive().nullable().optional(),
  timeOfDay: () => timeOfDaySchema,
  enumValue: <T extends z.EnumLike>(values: T) => z.nativeEnum(values),
}

/** The object shape of an entity schema, looking through refinements and transforms. */
export function objectShape(schema: unknown): z.ZodRawShape {
  let current = schema as { innerType?: () => unknown, shape?: z.ZodRawShape }
  while (typeof current?.innerType === 'function')
    current = current.innerType() as typeof current
  if (!current?.shape)
    throw new Error('Cannot read an object shape from this schema')
  return current.shape
}

/** A fresh, unrefined object schema with an entity schema's fields, for commands that take most of an entity. */
export function objectFromSchema(schema: unknown): z.ZodObject<z.ZodRawShape> {
  return z.object(objectShape(schema))
}
