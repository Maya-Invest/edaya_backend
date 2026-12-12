// The format worker only sees one table at a time. It has no school or storage bindings.
import { ImportFormatAdapter } from '../../edaya_backend/package/adaptor-import-format/src/index'
import { Buffer } from 'node:buffer'
const codec = new ImportFormatAdapter()
type Writer = Parameters<typeof codec.serialize>[0]
export async function importFormat(request: Request): Promise<Response> {
  try {
    const path = new URL(request.url).pathname
    if (request.method === 'POST' && path === '/serialize') {
      const { format, headers, rows, fileName, contentType, nextCursor } =
        (await request.json()) as Writer & {
          fileName: string
          contentType: string
          nextCursor?: string | null
        }
      const bytes = await codec.serialize({ format, headers, rows })
      return Response.json({
        fileName,
        contentType,
        base64: Buffer.from(bytes).toString('base64'),
        nextCursor,
      })
    }
    if (request.method === 'POST' && path.startsWith('/parse/')) {
      const bytes = new Uint8Array(await request.arrayBuffer())
      return Response.json(
        await codec.parse({ fileName: path.slice(7), bytes }),
      )
    }
    return new Response(null, { status: 404 })
  } catch (error) {
    const code = (error as { code?: string }).code
    if (code?.startsWith('IMPORT_'))
      return Response.json({ code, message: code }, { status: 409 })
    return new Response(null, { status: 500 })
  }
}
export default { fetch: importFormat }
