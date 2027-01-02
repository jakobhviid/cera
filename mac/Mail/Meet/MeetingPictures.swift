// A meeting's pictures in Cera Mail's Meet window: each tile's latest, NV12 as the core's media decoded it (the
// person's own camera under "me", the others' under their ID in the meeting), made a pixel buffer and shown by an
// `AVSampleBufferDisplayLayer` at once. Adapted from Vox Nubis's CallVideo.swift (`VideoTiles`, `VideoTileNSView`;
// MIT, Jakob Hviid; mac/Core/Meet/NOTICE.md).
import AppKit
@preconcurrency import AVFoundation
import CeraClientBridge
import CoreMedia
import SwiftUI

/// The pictures of one meeting, by tile, from the connection's reader; each view is given its tile's on the main
/// thread.
final class MeetingPictures: PictureListener, @unchecked Sendable {
    /// One's own tile, as the core names it (`cera_core::meeting::OWN_TILE`).
    static let own = "me"

    private let lock = NSLock()
    private var latest: [String: CVPixelBuffer] = [:]
    private var views: [String: [Weak]] = [:]
    /// Told on the main actor when a tile's picture comes or goes, so its tile shows the picture or the initials.
    var changed: (@MainActor (String, Bool) -> Void)?

    private struct Weak {
        weak var view: MeetingTileNSView?
    }

    func picture(tile: String, width: UInt32, height: UInt32, nv12: Data) {
        let buffer = nv12.isEmpty ? nil : Self.buffer(width: Int(width), height: Int(height), nv12: nv12)
        lock.lock()
        let had = latest[tile] != nil
        latest[tile] = buffer
        let shown = views[tile, default: []].compactMap(\.view)
        lock.unlock()
        nonisolated(unsafe) let picture = buffer
        DispatchQueue.main.async { [weak self] in
            MainActor.assumeIsolated {
                if let picture { for view in shown { view.show(picture) } }
                if had != (picture != nil) { self?.changed?(tile, picture != nil) }
            }
        }
    }

    /// Whether the tile has a picture now.
    func has(_ tile: String) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return latest[tile] != nil
    }

    func forgetAll() {
        lock.lock()
        latest = [:]
        lock.unlock()
    }

    @MainActor fileprivate func attach(_ view: MeetingTileNSView, to tile: String) {
        lock.lock()
        views[tile, default: []].removeAll { $0.view == nil || $0.view === view }
        views[tile, default: []].append(Weak(view: view))
        let buffer = latest[tile]
        lock.unlock()
        if let buffer { view.show(buffer) }
    }

    fileprivate func detach(_ view: MeetingTileNSView, from tile: String) {
        lock.lock()
        views[tile, default: []].removeAll { $0.view == nil || $0.view === view }
        lock.unlock()
    }

    /// NV12 bytes (the luma plane, then the chroma's interleaved) as a pixel buffer in the video range.
    static func buffer(width: Int, height: Int, nv12: Data) -> CVPixelBuffer? {
        guard width > 0, height > 0, nv12.count >= width * height * 3 / 2 else { return nil }
        var made: CVPixelBuffer?
        let attributes = [kCVPixelBufferIOSurfacePropertiesKey as String: [String: Any]()] as CFDictionary
        guard CVPixelBufferCreate(nil, width, height, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, attributes, &made) == kCVReturnSuccess,
              let buffer = made else { return nil }
        CVPixelBufferLockBaseAddress(buffer, [])
        defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
        nv12.withUnsafeBytes { raw in
            guard let source = raw.baseAddress else { return }
            for (plane, rows, offset) in [(0, height, 0), (1, height / 2, width * height)] {
                guard let destination = CVPixelBufferGetBaseAddressOfPlane(buffer, plane) else { continue }
                let stride = CVPixelBufferGetBytesPerRowOfPlane(buffer, plane)
                for row in 0..<rows {
                    memcpy(destination + row * stride, source + offset + row * width, width)
                }
            }
        }
        return buffer
    }
}

/// A tile's picture: an `AVSampleBufferDisplayLayer` given each picture as it comes, filling the tile (a screen's
/// fitted inside it, nothing cut off); one's own mirrored, as call apps show it.
final class MeetingTileNSView: NSView {
    private let display = AVSampleBufferDisplayLayer()
    private var tile = ""
    private weak var pictures: MeetingPictures?

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer = CALayer()
        layer?.addSublayer(display)
        display.videoGravity = .resizeAspectFill
    }

    required init?(coder: NSCoder) { nil }

    /// Clicks go through to the tile around it.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        display.frame = bounds
        CATransaction.commit()
    }

    func configure(tile: String, pictures: MeetingPictures, mirrored: Bool, fit: Bool) {
        display.setAffineTransform(mirrored ? CGAffineTransform(scaleX: -1, y: 1) : .identity)
        display.videoGravity = fit ? .resizeAspect : .resizeAspectFill
        guard tile != self.tile || pictures !== self.pictures else { return }
        if let old = self.pictures, !self.tile.isEmpty { old.detach(self, from: self.tile) }
        self.tile = tile
        self.pictures = pictures
        display.sampleBufferRenderer.flush()
        pictures.attach(self, to: tile)
    }

    func show(_ buffer: CVPixelBuffer) {
        var format: CMVideoFormatDescription?
        guard CMVideoFormatDescriptionCreateForImageBuffer(allocator: nil, imageBuffer: buffer, formatDescriptionOut: &format) == noErr,
              let format else { return }
        var timing = CMSampleTimingInfo(duration: .invalid, presentationTimeStamp: .invalid, decodeTimeStamp: .invalid)
        var sample: CMSampleBuffer?
        guard CMSampleBufferCreateReadyWithImageBuffer(allocator: nil, imageBuffer: buffer, formatDescription: format,
                                                       sampleTiming: &timing, sampleBufferOut: &sample) == noErr, let sample else { return }
        if let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true), CFArrayGetCount(attachments) > 0 {
            let first = unsafeBitCast(CFArrayGetValueAtIndex(attachments, 0), to: CFMutableDictionary.self)
            CFDictionarySetValue(first, Unmanaged.passUnretained(kCMSampleAttachmentKey_DisplayImmediately).toOpaque(),
                                 Unmanaged.passUnretained(kCFBooleanTrue).toOpaque())
        }
        let renderer = display.sampleBufferRenderer
        if renderer.status == .failed { renderer.flush() }
        renderer.enqueue(sample)
    }

    func stop() {
        if let pictures, !tile.isEmpty { pictures.detach(self, from: tile) }
        tile = ""
    }
}

/// A tile's picture in SwiftUI.
struct MeetingTilePicture: NSViewRepresentable {
    let tile: String
    let pictures: MeetingPictures
    var mirrored = false
    /// The whole picture shown inside the tile, as a shared screen is.
    var fit = false

    func makeNSView(context: Context) -> MeetingTileNSView {
        let view = MeetingTileNSView()
        view.configure(tile: tile, pictures: pictures, mirrored: mirrored, fit: fit)
        return view
    }

    func updateNSView(_ view: MeetingTileNSView, context: Context) {
        view.configure(tile: tile, pictures: pictures, mirrored: mirrored, fit: fit)
    }

    static func dismantleNSView(_ view: MeetingTileNSView, coordinator: ()) {
        view.stop()
    }
}
