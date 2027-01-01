// A Proton Meet meeting's microphone, speakers and camera on the Mac, in the core process (cera-bridge's
// `CallDevices`; ARCHITECTURE.md, "Proton Meet natively", the Mac's media path): the system's default devices, which
// is all MN5 offers (choosing them is MN6's). What the media do between these and the room (RNNoise and Opus, the
// voices mixed, VP8, the pictures for Cera Mail's window) is the bridge's (`cera_meet::media`).
//
// Adapted from Vox Nubis's CallAudio.swift and CallVideo.swift (MIT, Jakob Hviid; mac/Core/Meet/NOTICE.md).
@preconcurrency import AVFoundation
import CeraCoreBridge
import CoreMedia
import Foundation
import Synchronization
import os

final class MeetDevices: CallDevices, @unchecked Sendable {
    private let log: Logger
    private let audio: MeetAudio
    private let camera: MeetCamera

    init(tree: Tree) {
        log = tree.log
        audio = MeetAudio(log: tree.log)
        camera = MeetCamera(log: tree.log)
    }

    func start(feed: CallFeed) {
        audio.start(feed: feed)
        camera.attach(feed)
        log.notice("a meeting's microphone and speakers started")
    }

    func camera(on: Bool) {
        if on { camera.start() } else { camera.stop() }
    }

    func stop() {
        audio.stop()
        camera.stop()
        camera.attach(nil)
        log.notice("a meeting's devices stopped")
    }
}

/// The microphone and speakers: **one AVAudioEngine records and plays,** with macOS's voice processing on its input
/// node, so the echo canceller hears everything the meeting plays (Vox Nubis's CallAudio).
/// - The microphone: a tap on the input node, channel 0 converted to 48 kHz mono, into a ring.
/// - The speakers: an `AVAudioSourceNode` reading 48 kHz mono from a second ring into the main mixer.
/// - The pump, a thread of its own, moves 10 ms frames between the rings and the meeting every 5 ms: the render
///   callback never waits on the bridge, and the speakers' ring is kept at no more than 30 ms.
final class MeetAudio: @unchecked Sendable {
    /// 10 ms at 48 kHz.
    static let frame = 480
    static let speakersQueued = 3 * frame

    private let log: Logger
    private let lock = NSLock()
    private var engine: AVAudioEngine?
    private var converter: AVAudioConverter?
    private let fromMicrophone = SampleRing(capacity: 48_000)
    private let toSpeakers = SampleRing(capacity: 4_800)
    private let feed = OSAllocatedUnfairLock<CallFeed?>(initialState: nil)
    private let pumping = Atomic<Bool>(false)
    private let format48 = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 1, interleaved: false)!

    init(log: Logger) {
        self.log = log
    }

    func start(feed: CallFeed) {
        stop()
        self.feed.withLock { $0 = feed }
        lock.lock()
        defer { lock.unlock() }
        if !open(voiceProcessing: true) {
            // Voice processing fails on some devices only once the engine starts (the test VM's virtual one).
            log.notice("meeting audio: trying again without voice processing")
            _ = open(voiceProcessing: false)
        }
        startPump()
    }

    private func open(voiceProcessing wanted: Bool) -> Bool {
        let engine = AVAudioEngine()
        let input = engine.inputNode
        if wanted {
            do {
                try input.setVoiceProcessingEnabled(true)
            } catch {
                log.error("meeting audio: voice processing would not start: \(error.localizedDescription, privacy: .public)")
            }
        }
        let inputFormat = input.outputFormat(forBus: 0)
        if inputFormat.sampleRate > 0, inputFormat.channelCount > 0,
           let mono = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: inputFormat.sampleRate, channels: 1, interleaved: false) {
            converter = inputFormat.sampleRate == 48_000 ? nil : AVAudioConverter(from: mono, to: format48)
            input.installTap(onBus: 0, bufferSize: 960, format: inputFormat) { [weak self] buffer, _ in
                self?.recorded(buffer, mono: mono)
            }
        } else {
            log.notice("meeting audio: no microphone to record from")
        }
        let ring = toSpeakers
        let source = AVAudioSourceNode(format: format48) { _, _, frames, list -> OSStatus in
            for buffer in UnsafeMutableAudioBufferListPointer(list) {
                guard let samples = buffer.mData?.assumingMemoryBound(to: Float.self) else { continue }
                let wanted = Int(frames)
                let got = ring.read(into: samples, count: wanted)
                if got < wanted { samples.advanced(by: got).update(repeating: 0, count: wanted - got) }
            }
            return noErr
        }
        engine.attach(source)
        engine.connect(source, to: engine.mainMixerNode, format: format48)
        engine.prepare()
        do {
            try engine.start()
        } catch {
            log.error("meeting audio: the engine would not start: \(error.localizedDescription, privacy: .public)")
            input.removeTap(onBus: 0)
            converter = nil
            return false
        }
        self.engine = engine
        log.notice("meeting audio: the engine runs, voice processing \(input.isVoiceProcessingEnabled ? "on" : "off", privacy: .public)")
        return true
    }

    func stop() {
        pumping.store(false, ordering: .relaxed)
        feed.withLock { $0 = nil }
        lock.lock()
        defer { lock.unlock() }
        if let engine {
            engine.inputNode.removeTap(onBus: 0)
            engine.stop()
        }
        engine = nil
        converter = nil
    }

    /// A buffer from the tap: channel 0, at 48 kHz, into the ring.
    private func recorded(_ buffer: AVAudioPCMBuffer, mono: AVAudioFormat) {
        guard let channel = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return }
        let count = Int(buffer.frameLength)
        guard let converter else {
            fromMicrophone.write(UnsafeBufferPointer(start: channel, count: count))
            return
        }
        guard let single = AVAudioPCMBuffer(pcmFormat: mono, frameCapacity: buffer.frameLength) else { return }
        single.frameLength = buffer.frameLength
        single.floatChannelData?[0].update(from: channel, count: count)
        let capacity = AVAudioFrameCount(Double(count) * 48_000 / mono.sampleRate) + 32
        guard let converted = AVAudioPCMBuffer(pcmFormat: format48, frameCapacity: capacity) else { return }
        nonisolated(unsafe) var given = false
        var error: NSError?
        converter.convert(to: converted, error: &error) { _, status in
            if given {
                status.pointee = .noDataNow
                return nil
            }
            given = true
            status.pointee = .haveData
            return single
        }
        if let samples = converted.floatChannelData?[0], converted.frameLength > 0 {
            fromMicrophone.write(UnsafeBufferPointer(start: samples, count: Int(converted.frameLength)))
        }
    }

    private func startPump() {
        guard !pumping.exchange(true, ordering: .relaxed) else { return }
        let thread = Thread { [weak self] in
            var frame = [Float](repeating: 0, count: MeetAudio.frame)
            while let audio = self, audio.pumping.load(ordering: .relaxed) {
                audio.pumpOnce(&frame)
                usleep(5_000)
            }
        }
        thread.name = "dev.hviid.Cera.meeting-audio"
        thread.qualityOfService = .userInteractive
        thread.start()
    }

    private func pumpOnce(_ frame: inout [Float]) {
        guard let feed = feed.withLock({ $0 }) else { return }
        while fromMicrophone.count >= Self.frame {
            frame.withUnsafeMutableBufferPointer { buffer in
                _ = fromMicrophone.read(into: buffer.baseAddress!, count: Self.frame)
            }
            feed.microphone(samples: frame)
        }
        while toSpeakers.count < Self.speakersQueued {
            let played = feed.speakers()
            guard !played.isEmpty else { break }
            _ = played.withUnsafeBufferPointer { toSpeakers.write($0) }
        }
    }
}

/// A ring of samples for one writer and one reader on different threads, without a lock: the render callback reads
/// it on Core Audio's real-time thread (Vox Nubis's).
final class SampleRing: @unchecked Sendable {
    private let capacity: Int
    private let storage: UnsafeMutablePointer<Float>
    private let written = Atomic<Int>(0)
    private let taken = Atomic<Int>(0)

    init(capacity: Int) {
        self.capacity = capacity
        storage = .allocate(capacity: capacity)
        storage.initialize(repeating: 0, count: capacity)
    }

    deinit {
        storage.deallocate()
    }

    var count: Int { written.load(ordering: .acquiring) - taken.load(ordering: .acquiring) }

    @discardableResult
    func write(_ samples: UnsafeBufferPointer<Float>) -> Int {
        let end = written.load(ordering: .relaxed)
        let free = capacity - (end - taken.load(ordering: .acquiring))
        let count = min(free, samples.count)
        for index in 0..<count { storage[(end + index) % capacity] = samples[index] }
        written.store(end + count, ordering: .releasing)
        return count
    }

    func read(into destination: UnsafeMutablePointer<Float>, count wanted: Int) -> Int {
        let start = taken.load(ordering: .relaxed)
        let count = min(wanted, written.load(ordering: .acquiring) - start)
        for index in 0..<count { destination[index] = storage[(start + index) % capacity] }
        taken.store(start + count, ordering: .releasing)
        return count
    }
}

/// The system's default camera, through an `AVCaptureSession`, scaled by the capture to 360 lines in its own shape, as
/// NV12, each picture handed to the meeting as I420. It runs only while the person's camera is on (Vox Nubis's
/// CameraCapture, without its device choice and test source, which the bridge's test sources replace).
final class MeetCamera: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate, @unchecked Sendable {
    private let log: Logger
    private let queue = DispatchQueue(label: "dev.hviid.Cera.meeting-camera", qos: .userInitiated)
    private var session: AVCaptureSession?
    private let feed = OSAllocatedUnfairLock<CallFeed?>(initialState: nil)

    init(log: Logger) {
        self.log = log
    }

    func attach(_ feed: CallFeed?) {
        self.feed.withLock { $0 = feed }
    }

    func start() {
        queue.async { [self] in
            stopNow()
            guard let device = AVCaptureDevice.default(for: .video) else {
                log.notice("meeting camera: this Mac has none")
                return
            }
            guard let input = try? AVCaptureDeviceInput(device: device) else {
                log.error("meeting camera: it cannot be opened")
                return
            }
            let session = AVCaptureSession()
            session.beginConfiguration()
            guard session.canAddInput(input) else {
                session.commitConfiguration()
                log.error("meeting camera: it cannot be used")
                return
            }
            session.addInput(input)
            let output = AVCaptureVideoDataOutput()
            let dimensions = CMVideoFormatDescriptionGetDimensions(device.activeFormat.formatDescription)
            let aspect = dimensions.height > 0 ? Double(dimensions.width) / Double(dimensions.height) : 16.0 / 9.0
            let height = min(360, Int(dimensions.height > 0 ? dimensions.height : 360)) & ~1
            let width = Int((Double(height) * aspect).rounded()) & ~1
            output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
                                    kCVPixelBufferWidthKey as String: width, kCVPixelBufferHeightKey as String: height]
            output.alwaysDiscardsLateVideoFrames = true
            output.setSampleBufferDelegate(self, queue: queue)
            if session.canAddOutput(output) { session.addOutput(output) }
            session.commitConfiguration()
            session.startRunning()
            self.session = session
            log.notice("meeting camera: started at \(width, privacy: .public)x\(height, privacy: .public)")
        }
    }

    func stop() {
        queue.async { [self] in stopNow() }
    }

    private func stopNow() {
        guard let session else { return }
        session.stopRunning()
        self.session = nil
        log.notice("meeting camera: stopped")
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard let buffer = CMSampleBufferGetImageBuffer(sampleBuffer), let feed = feed.withLock({ $0 }),
              let (width, height, i420) = Self.i420(buffer) else { return }
        feed.camera(width: width, height: height, i420: i420)
    }

    /// An NV12 pixel buffer as I420: the luma plane row by row, then the chroma's two planes apart.
    static func i420(_ buffer: CVPixelBuffer) -> (UInt32, UInt32, Data)? {
        guard CVPixelBufferGetPlaneCount(buffer) == 2 else { return nil }
        CVPixelBufferLockBaseAddress(buffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        let width = CVPixelBufferGetWidth(buffer) & ~1, height = CVPixelBufferGetHeight(buffer) & ~1
        guard width > 0, height > 0, let luma = CVPixelBufferGetBaseAddressOfPlane(buffer, 0),
              let chroma = CVPixelBufferGetBaseAddressOfPlane(buffer, 1) else { return nil }
        let lumaStride = CVPixelBufferGetBytesPerRowOfPlane(buffer, 0), chromaStride = CVPixelBufferGetBytesPerRowOfPlane(buffer, 1)
        let (halfWidth, halfHeight) = (width / 2, height / 2)
        var out = Data(count: width * height + 2 * halfWidth * halfHeight)
        out.withUnsafeMutableBytes { raw in
            let bytes = raw.bindMemory(to: UInt8.self)
            let y = luma.assumingMemoryBound(to: UInt8.self), uv = chroma.assumingMemoryBound(to: UInt8.self)
            for row in 0..<height {
                memcpy(bytes.baseAddress! + row * width, y + row * lumaStride, width)
            }
            let u = width * height, v = u + halfWidth * halfHeight
            for row in 0..<halfHeight {
                let line = uv + row * chromaStride
                for column in 0..<halfWidth {
                    bytes[u + row * halfWidth + column] = line[column * 2]
                    bytes[v + row * halfWidth + column] = line[column * 2 + 1]
                }
            }
        }
        return (UInt32(width), UInt32(height), out)
    }
}
