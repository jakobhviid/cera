// The pictures of the Mail list's senders (DESIGN.md, "Sender pictures"). Which picture a sender gets is the core's
// (`cera_core::senders`, over `ContactsRequest.senderPictures`, the store only, never a request to Proton); this asks
// for the rows in sight once, keeps what came, and puts a logo that would vanish on the list's ground on the plate
// the core's maths (`pictureOnPlate`) chooses. Initials show until a picture comes, and stay where none is allowed.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import Observation

@MainActor
@Observable
final class SenderPictures {
    /// What one row's sender got: the picture, whether Proton vouches for it, and the lookalike's warning.
    struct Shown {
        var image: NSImage?
        var verified: Bool
        var lookalike: String?
        var dark: Bool
        var at: Date
    }

    /// Each row's, by its key.
    @ObservationIgnored private(set) var shown: [String: Shown] = [:]
    @ObservationIgnored private var asking: Set<String> = []
    @ObservationIgnored private var waiting: Set<String> = []
    @ObservationIgnored private var flushing = false
    /// Told the keys whose pictures came, for the list to draw them.
    @ObservationIgnored var arrived: (@MainActor (Set<String>) -> Void)?

    /// Asks for the rows in `keys` whose picture is not kept (or was none a while ago, or was for the other style).
    func want(_ keys: [String]) {
        let dark = Self.isDark
        let life = TimeInterval(noPictureLifeSeconds())
        let new = keys.filter { key in
            guard !asking.contains(key), !waiting.contains(key) else { return false }
            guard let kept = shown[key] else { return true }
            return kept.dark != dark || (kept.image == nil && Date().timeIntervalSince(kept.at) > life)
        }
        guard !new.isEmpty else { return }
        waiting.formUnion(new)
        // The rows drawn together ask together, once.
        guard !flushing else { return }
        flushing = true
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(30))
            flushing = false
            let batch = Array(waiting)
            waiting = []
            ask(batch, dark: dark)
        }
    }

    private func ask(_ new: [String], dark: Bool) {
        guard !new.isEmpty, let client = ClientModel.shared.client else { return }
        asking.formUnion(new)
        Task { @MainActor in
            let answer = await client.contacts(request: .senderPictures(keys: new, dark: dark))
            asking.subtract(new)
            guard case .senderPictures(let found) = answer else { return }
            var came: Set<String> = []
            for row in found {
                let image = row.picture.flatMap { Data(base64Encoded: $0) }.flatMap { NSImage(data: $0) }
                    .map { Self.fitted($0) }
                let now = Shown(image: image, verified: row.verified, lookalike: row.lookalike, dark: dark, at: Date())
                let old = shown[row.key]
                if image != nil || old?.image != nil || old?.verified != now.verified || old?.lookalike != now.lookalike {
                    came.insert(row.key)
                }
                shown[row.key] = now
            }
            if !came.isEmpty { arrived?(came) }
        }
    }

    /// The pictures drawn again (the style turned, a contact's photo changed): all asked for anew.
    func forget() { shown = [:] }

    static var isDark: Bool {
        NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
    }

    /// `image` as it is, or on the plate the core's rule picks where it would not stand out on the list's ground.
    private static func fitted(_ image: NSImage) -> NSImage {
        guard let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil), cg.width > 0, cg.height > 0 else {
            return image
        }
        let (width, height) = (cg.width, cg.height)
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        let space = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
        let drawn = pixels.withUnsafeMutableBytes { raw -> Bool in
            guard let context = CGContext(
                data: raw.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            context.draw(cg, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        guard drawn else { return image }
        // The core's maths reads pixels not premultiplied.
        for at in stride(from: 0, to: pixels.count, by: 4) {
            let alpha = Int(pixels[at + 3])
            guard alpha > 0, alpha < 255 else { continue }
            for channel in 0..<3 { pixels[at + channel] = UInt8(min(255, Int(pixels[at + channel]) * 255 / alpha)) }
        }
        var ground: [Double] = [0.98, 0.98, 0.98]
        NSApp.effectiveAppearance.performAsCurrentDrawingAppearance {
            if let colour = NSColor.controlBackgroundColor.usingColorSpace(.sRGB) {
                ground = [Double(colour.redComponent), Double(colour.greenComponent), Double(colour.blueComponent)]
            }
        }
        guard let plated = pictureOnPlate(rgba: Data(pixels), ground: ground),
              let provider = CGDataProvider(data: plated as CFData),
              let made = CGImage(
                width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4, space: space,
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue), provider: provider,
                decode: nil, shouldInterpolate: true, intent: .defaultIntent) else { return image }
        return NSImage(cgImage: made, size: NSSize(width: width, height: height))
    }
}
#endif
