import { afterEach, describe, expect, it, vi } from 'vitest'
import { ReceiptImageError, encodeReceiptImage } from './receiptImage'

const tinyPng = Uint8Array.from([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d,
])

describe('encodeReceiptImage', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it('rejects empty files and unsupported MIME types with invalid', async () => {
    const empty = new File([], 'empty.png', { type: 'image/png' })
    await expect(encodeReceiptImage(empty)).rejects.toMatchObject({
      name: 'ReceiptImageError',
      code: 'invalid',
    })

    const svg = new File(['<svg></svg>'], 'bad.svg', { type: 'image/svg+xml' })
    await expect(encodeReceiptImage(svg)).rejects.toBeInstanceOf(ReceiptImageError)
    await expect(encodeReceiptImage(svg)).rejects.toMatchObject({ code: 'invalid' })
  })

  it('rejects raw files above 10 MiB and uncompressed fallback above 4 MiB with too_large', async () => {
    const over10 = new File([new Uint8Array(10 * 1024 * 1024 + 1)], 'huge.png', {
      type: 'image/png',
    })
    await expect(encodeReceiptImage(over10)).rejects.toMatchObject({ code: 'too_large' })

    // No createImageBitmap in jsdom -> falls back to raw base64 and enforces 4 MiB limit.
    const over4 = new File([new Uint8Array(4 * 1024 * 1024 + 10)], 'raw.png', {
      type: 'image/png',
    })
    await expect(encodeReceiptImage(over4)).rejects.toMatchObject({ code: 'too_large' })
  })

  it('downscales oversized images to max 1600px JPEG via canvas without upscaling small images', async () => {
    const jpegDataUrl = 'data:image/jpeg;base64,/9j/4AAQSkZJRgABAQAA'
    const ctx = {
      fillStyle: '',
      fillRect: vi.fn(),
      drawImage: vi.fn(),
    } as unknown as CanvasRenderingContext2D

    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(ctx)
    const toDataURL = vi
      .spyOn(HTMLCanvasElement.prototype, 'toDataURL')
      .mockReturnValue(jpegDataUrl)

    const closeLarge = vi.fn()
    vi.stubGlobal(
      'createImageBitmap',
      vi.fn().mockResolvedValueOnce({ width: 3200, height: 2400, close: closeLarge }),
    )

    const file = new File([tinyPng], 'photo.png', { type: 'image/png' })
    const result = await encodeReceiptImage(file)
    expect(result).toBe(jpegDataUrl)
    expect(closeLarge).toHaveBeenCalledTimes(1)
    expect(ctx.drawImage).toHaveBeenCalledWith(expect.anything(), 0, 0, 1600, 1200)
    expect(toDataURL).toHaveBeenCalledWith('image/jpeg', 0.82)

    const closeSmall = vi.fn()
    vi.stubGlobal(
      'createImageBitmap',
      vi.fn().mockResolvedValueOnce({ width: 400, height: 300, close: closeSmall }),
    )
    const smallResult = await encodeReceiptImage(file)
    expect(smallResult).toBe(jpegDataUrl)
    expect(closeSmall).toHaveBeenCalledTimes(1)
    expect(ctx.drawImage).toHaveBeenLastCalledWith(expect.anything(), 0, 0, 400, 300)
  })
})
