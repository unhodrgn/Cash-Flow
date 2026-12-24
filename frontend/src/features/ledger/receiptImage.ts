export type ReceiptImageErrorCode = 'invalid' | 'too_large'

export class ReceiptImageError extends Error {
  readonly code: ReceiptImageErrorCode

  constructor(code: ReceiptImageErrorCode) {
    super(code)
    this.name = 'ReceiptImageError'
    this.code = code
  }
}

const ALLOWED_MIME_TYPES = new Set(['image/jpeg', 'image/png', 'image/webp'])
const MAX_RAW_BYTES = 10 * 1024 * 1024
const MAX_DECODED_BYTES = 4 * 1024 * 1024
const MAX_DIMENSION = 1600
const JPEG_QUALITY = 0.82
const B64_CHUNK_BYTES = 8192

async function tryCompressToJpeg(file: File): Promise<string | null> {
  if (typeof document === 'undefined' || typeof createImageBitmap !== 'function') {
    return null
  }
  try {
    const bitmap = await createImageBitmap(file)
    try {
      const longest = Math.max(bitmap.width, bitmap.height)
      if (longest <= 0) return null
      const scale = longest > MAX_DIMENSION ? MAX_DIMENSION / longest : 1
      const width = Math.max(1, Math.round(bitmap.width * scale))
      const height = Math.max(1, Math.round(bitmap.height * scale))
      const canvas = document.createElement('canvas')
      canvas.width = width
      canvas.height = height
      const ctx = canvas.getContext('2d')
      if (!ctx) return null
      ctx.fillStyle = '#ffffff'
      ctx.fillRect(0, 0, width, height)
      ctx.drawImage(bitmap, 0, 0, width, height)
      const dataUrl = canvas.toDataURL('image/jpeg', JPEG_QUALITY)
      return dataUrl.startsWith('data:image/jpeg;base64,') ? dataUrl : null
    } finally {
      bitmap.close()
    }
  } catch {
    return null
  }
}

async function readRawDataUrl(file: File, mime: string): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer())
  let binary = ''
  for (let i = 0; i < bytes.length; i += B64_CHUNK_BYTES) {
    binary += String.fromCharCode(...bytes.subarray(i, i + B64_CHUNK_BYTES))
  }
  return `data:${mime};base64,${btoa(binary)}`
}

export async function encodeReceiptImage(file: File): Promise<string> {
  const mime = file.type.toLowerCase()
  if (!ALLOWED_MIME_TYPES.has(mime) || file.size <= 0) {
    throw new ReceiptImageError('invalid')
  }
  if (file.size > MAX_RAW_BYTES) {
    throw new ReceiptImageError('too_large')
  }

  const dataUrl = (await tryCompressToJpeg(file)) ?? (await readRawDataUrl(file, mime))
  const payload = dataUrl.slice(dataUrl.indexOf(',') + 1)
  const pad = payload.endsWith('==') ? 2 : payload.endsWith('=') ? 1 : 0
  const decodedBytes = (payload.length * 3) / 4 - pad

  if (decodedBytes <= 0) {
    throw new ReceiptImageError('invalid')
  }
  if (decodedBytes > MAX_DECODED_BYTES) {
    throw new ReceiptImageError('too_large')
  }

  return dataUrl
}
