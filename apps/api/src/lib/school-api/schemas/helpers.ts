import { timeOfDaySchema } from '@edaya/core'
import { z } from '@hono/zod-openapi'

export type AnySchema = z.ZodTypeAny
export type ObjectSchema = z.ZodObject<z.ZodRawShape>

/**
 * Accepts a raw shape from either plain zod or @hono/zod-openapi.
 * Uses Record<string, unknown> to bridge the structural incompatibility
 * between the two zod module augmentations.
 */
type AnyZodRawShape = Record<string, unknown>

interface SchemaWithInnerType {
  innerType: () => unknown
}

interface SchemaWithShape {
  shape: unknown
}

function hasInnerType(schema: unknown): schema is SchemaWithInnerType {
  return typeof schema === 'object'
    && schema !== null
    && 'innerType' in schema
    && typeof schema.innerType === 'function'
}

function hasShape(schema: unknown): schema is SchemaWithShape {
  return typeof schema === 'object'
    && schema !== null
    && 'shape' in schema
}

function schemaDescription(schema: unknown): string {
  if (typeof schema !== 'object' || schema === null) {
    return typeof schema
  }
  const constructorName = (schema as { constructor?: { name?: string } }).constructor?.name
  return constructorName ?? 'unknown schema'
}

/**
 * Extracts the inner ZodObject.shape from a schema that may be
 * wrapped in ZodEffects (via .refine() / .superRefine() / .transform()).
 * If the schema is already a ZodObject, returns .shape directly.
 */
export function unwrapShape(schema: unknown): AnyZodRawShape {
  // Duck-type check for ZodEffects (works across zod module instances)
  if (hasInnerType(schema)) {
    return unwrapShape(schema.innerType())
  }
  // Duck-type check for ZodObject
  if (hasShape(schema)) {
    return schema.shape as AnyZodRawShape
  }
  throw new Error(`Cannot unwrap shape from ${schemaDescription(schema)}`)
}

export function objectShape(schema: unknown): z.ZodRawShape {
  return unwrapShape(schema) as z.ZodRawShape
}

export function objectFromSchema(schema: unknown): z.ZodObject<z.ZodRawShape> {
  return z.object(objectShape(schema))
}

export function lazySchema<T>(schemaFactory: () => unknown): z.ZodType<T> {
  return z.lazy(() => schemaFactory() as z.ZodTypeAny) as z.ZodType<T>
}

export function responseSchema<T>(openApiName: string, shape: AnyZodRawShape): z.ZodType<T> {
  return z.object(shape as z.ZodRawShape).openapi(openApiName) as unknown as z.ZodType<T>
}

export function valueSchema<T>(shape: AnyZodRawShape): z.ZodType<T> {
  return z.object(shape as z.ZodRawShape) as unknown as z.ZodType<T>
}

export function namedObjectSchema(openApiName: string, shape: AnyZodRawShape): z.ZodObject<z.ZodRawShape> {
  return z.object(shape as z.ZodRawShape).openapi(openApiName) as unknown as z.ZodObject<z.ZodRawShape>
}

export function arraySchema(itemSchema: AnySchema): AnySchema {
  return z.array(itemSchema)
}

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

const queryOptionFields = new WeakMap<z.ZodTypeAny, readonly string[]>()
const queryOptionFieldSchemas = new WeakMap<z.ZodTypeAny, Record<string, z.ZodTypeAny>>()

export function getQueryOptionFields(schema: z.ZodTypeAny): readonly string[] {
  return queryOptionFields.get(schema) ?? []
}

export function getQueryOptionFieldSchemas(schema: z.ZodTypeAny): Record<string, z.ZodTypeAny> {
  return queryOptionFieldSchemas.get(schema) ?? {}
}

function createFieldFilterSchema(valueSchema: z.ZodTypeAny, searchable = false) {
  return z.union([
    valueSchema,
    z.object({
      ...(searchable ? { $contains: z.string().max(200).optional() } : {}),
      $eq: valueSchema.optional(),
      $ne: valueSchema.optional(),
      $in: z.array(valueSchema).optional(),
      $nin: z.array(valueSchema).optional(),
      $exists: z.boolean().optional(),
      $gt: valueSchema.optional(),
      $gte: valueSchema.optional(),
      $lt: valueSchema.optional(),
      $lte: valueSchema.optional(),
    }).strict(),
  ])
}

const sortOptionSchema = z.object({
  field: z.string(),
  direction: z.enum(['asc', 'desc']),
})

let filterCounter = 0

export function createQueryOptionsSchema<T extends Record<string, unknown>>(
  allowedFields: Record<keyof T, z.ZodTypeAny>,
  entityName?: string,
  searchableFields: readonly string[] = [],
) {
  const filterShape: Record<string, z.ZodTypeAny> = {}
  for (const key of Object.keys(allowedFields) as Array<keyof T>) {
    filterShape[key as string] = createFieldFilterSchema(allowedFields[key], searchableFields.includes(key as string)).optional()
  }

  const schemaName = entityName ?? `Filter_${++filterCounter}`

  // Filters are strict: a field or operator the entity does not declare is a 400, not silently
  // dropped, which would return the list unfiltered.
  const baseFilterSchema: z.ZodTypeAny = z.lazy(() =>
    z.object({
      ...filterShape,
      $and: z.array(baseFilterSchema).optional(),
      $or: z.array(baseFilterSchema).optional(),
      $not: baseFilterSchema.optional(),
    }).strict(),
  ).openapi(schemaName, { type: 'object' })

  const queryOptionsSchema: z.ZodTypeAny = z.object({
    ...filterShape,
    $and: z.array(baseFilterSchema).optional(),
    $or: z.array(baseFilterSchema).optional(),
    $not: baseFilterSchema.optional(),
    $orderBy: z.array(sortOptionSchema).optional(),
    $limit: z.number().int().positive().optional(),
    $offset: z.number().int().nonnegative().optional(),
  }).strict().openapi(`${schemaName}Query`)

  queryOptionFields.set(queryOptionsSchema, Object.keys(allowedFields))
  queryOptionFieldSchemas.set(queryOptionsSchema, allowedFields as Record<string, z.ZodTypeAny>)

  return queryOptionsSchema
}
