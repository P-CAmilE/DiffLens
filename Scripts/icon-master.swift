// Prepare the 1024 px PNG masters for iconutil and the Windows ICO frames.
import AppKit

let artwork = try Data(contentsOf: URL(fileURLWithPath: "assets/rust-style.png"))
guard let image = NSBitmapImageRep(data: artwork)?.cgImage, image.width == image.height else {
    fatalError("Expected a square PNG in assets/rust-style.png")
}

func export(_ path: String, inset: CGFloat, corner: CGFloat) throws {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 1024, pixelsHigh: 1024,
                                  bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
                                  isPlanar: false, colorSpaceName: .deviceRGB,
                                  bytesPerRow: 0, bitsPerPixel: 0)!
    let context = NSGraphicsContext(bitmapImageRep: bitmap)!.cgContext
    let canvas = CGRect(x: 0, y: 0, width: 1024, height: 1024)
    let tile = canvas.insetBy(dx: inset, dy: inset)
    context.clear(canvas)
    context.addPath(CGPath(roundedRect: tile, cornerWidth: corner, cornerHeight: corner, transform: nil))
    context.clip()
    context.interpolationQuality = .high
    context.draw(image, in: tile)
    try bitmap.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: path))
}

// Use the full tile at small Windows sizes and leave room around the Dock icon.
try export(CommandLine.arguments[1], inset: 0, corner: 176)
try export(CommandLine.arguments[2], inset: 100, corner: 185)
