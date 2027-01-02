// Sharing the screen in a Proton Meet meeting, in the core process (ARCHITECTURE.md, "Proton Meet natively", the Mac's
// media path; DESIGN.md, "Proton Meet in Cera"): the system's own picker (`SCContentSharingPicker`), which lists
// displays, apps and windows as macOS draws them and counts as the person's consent, then a ScreenCaptureKit stream of
// what was chosen, at most 1280 by 720 in its own shape and 10 pictures a second, as NV12, handed to the meeting as
// I420 (`CallFeed.screen`). The meeting puts it in 1280 by 720 with borders, makes it VP8 and sends it as a track of its
// own, and sends the last picture again while nothing changes; macOS shows its own sharing item in the menu bar while
// it runs, and its Stop ends the share as the meeting's button does.
//
// What came of it (the picker closed, refused, failed, ended from outside) is told to the meeting for the core to word;
// nothing here says a word to the person.
//
// Adapted from Vox Nubis's ScreenShare.swift (MIT, Jakob Hviid; mac/Core/Meet/NOTICE.md).
import AppKit
import CeraCoreBridge
import CoreMedia
@preconcurrency import ScreenCaptureKit
import os

final class MeetScreen: NSObject, SCContentSharingPickerObserver, SCStreamDelegate, SCStreamOutput, @unchecked Sendable {
    /// What a shared screen is sent at (`cera_meet::media::SCREEN_WIDTH` and `SCREEN_HEIGHT`, `SCREEN_FPS`).
    private static let width = 1280, height = 720, fps = 10

    /// What came of the share, for the meeting.
    var tell: (@Sendable (CallShare) -> Void)?

    private let log: Logger
    private let queue = DispatchQueue(label: "dev.hviid.Cera.meeting-screen", qos: .userInitiated)
    private let lock = NSLock()
    private var stream: SCStream?
    private var feed: CallFeed?

    init(log: Logger) {
        self.log = log
    }

    func attach(_ feed: CallFeed?) {
        lock.lock()
        self.feed = feed
        lock.unlock()
    }

    /// Opens the system's picker; the share starts once something is chosen.
    @MainActor func pick() {
        let picker = SCContentSharingPicker.shared
        var configuration = SCContentSharingPickerConfiguration()
        configuration.allowedPickerModes = [.singleDisplay, .singleWindow, .singleApplication]
        picker.defaultConfiguration = configuration
        picker.maximumStreamCount = 1
        picker.remove(self)
        picker.add(self)
        picker.isActive = true
        picker.present()
        log.notice("meeting screen: the system's picker is shown")
    }

    /// Ends the share and closes the picker (the meeting's Stop Sharing, leaving the meeting, the picker's answer).
    func stop() {
        lock.lock()
        let stream = stream
        self.stream = nil
        lock.unlock()
        stream?.stopCapture { _ in }
        DispatchQueue.main.async {
            let picker = SCContentSharingPicker.shared
            picker.remove(self)
            picker.isActive = false
        }
        if stream != nil { log.notice("meeting screen: the share stopped") }
    }

    // MARK: The picker

    func contentSharingPicker(_ picker: SCContentSharingPicker, didUpdateWith filter: SCContentFilter, for stream: SCStream?) {
        if let stream {
            stream.updateContentFilter(filter) { _ in }
            stream.updateConfiguration(Self.configuration(for: filter)) { _ in }
            return
        }
        start(filter)
    }

    func contentSharingPicker(_ picker: SCContentSharingPicker, didCancelFor stream: SCStream?) {
        lock.lock()
        let sharing = self.stream != nil
        lock.unlock()
        if !sharing {
            log.notice("meeting screen: the picker was closed")
            tell?(.cancelled)
        }
    }

    func contentSharingPickerStartDidFailWithError(_ error: any Error) {
        log.error("meeting screen: the picker failed: \(error.localizedDescription, privacy: .public)")
        tell?(Self.report(error))
    }

    // MARK: The stream

    /// The picture's size: its shape kept, as large as fits in 1280 by 720, never enlarged, both sides even.
    private static func configuration(for filter: SCContentFilter) -> SCStreamConfiguration {
        let configuration = SCStreamConfiguration()
        let scale = CGFloat(filter.pointPixelScale)
        let pixels = CGSize(width: max(1, filter.contentRect.width * scale), height: max(1, filter.contentRect.height * scale))
        let fit = min(1, CGFloat(width) / pixels.width, CGFloat(height) / pixels.height)
        configuration.width = max(2, Int(pixels.width * fit) & ~1)
        configuration.height = max(2, Int(pixels.height * fit) & ~1)
        configuration.pixelFormat = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        configuration.colorMatrix = CGDisplayStream.yCbCrMatrix_ITU_R_601_4
        configuration.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(fps))
        configuration.showsCursor = true
        configuration.queueDepth = 4
        return configuration
    }

    /// What macOS's error says of why it did not start: the person's refusal (Screen Recording off for Cera) or another.
    private static func report(_ error: any Error) -> CallShare {
        let said = error as NSError
        if said.domain == SCStreamErrorDomain, said.code == SCStreamError.Code.userDeclined.rawValue { return .refused }
        return .failed
    }

    private func start(_ filter: SCContentFilter) {
        let configuration = Self.configuration(for: filter)
        let stream = SCStream(filter: filter, configuration: configuration, delegate: self)
        do {
            try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        } catch {
            log.error("meeting screen: the stream took no output: \(error.localizedDescription, privacy: .public)")
            tell?(.failed)
            return
        }
        lock.lock()
        self.stream = stream
        lock.unlock()
        stream.startCapture { [weak self] error in
            guard let self, let error else {
                self?.log.notice("meeting screen: sharing at \(configuration.width, privacy: .public)x\(configuration.height, privacy: .public)")
                return
            }
            log.error("meeting screen: the stream did not start: \(error.localizedDescription, privacy: .public)")
            lock.lock()
            if self.stream === stream { self.stream = nil }
            lock.unlock()
            tell?(Self.report(error))
        }
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, sampleBuffer.isValid, let buffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        // Only complete pictures: an idle or blank one carries nothing new.
        if let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
           let raw = attachments.first?[.status] as? Int, let status = SCFrameStatus(rawValue: raw), status != .complete {
            return
        }
        lock.lock()
        let feed = feed
        lock.unlock()
        guard let feed, let (width, height, i420) = MeetCamera.i420(buffer) else { return }
        feed.screen(width: width, height: height, i420: i420)
    }

    func stream(_ stream: SCStream, didStopWithError error: any Error) {
        lock.lock()
        let ours = self.stream === stream
        if ours { self.stream = nil }
        lock.unlock()
        guard ours else { return }
        let said = error as NSError
        log.notice("meeting screen: the system stopped it: \(error.localizedDescription, privacy: .public)")
        // The person's own Stop in the menu bar is the end of a share; anything else is a failure.
        let stopped = said.domain == SCStreamErrorDomain && said.code == SCStreamError.Code.userStopped.rawValue
        tell?(stopped ? .ended : Self.report(error) == .refused ? .refused : .failed)
    }
}
