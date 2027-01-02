// A Proton Meet meeting's microphone, speakers, camera and screen on the Mac, in the core process (cera-bridge's
// `CallDevices`; ARCHITECTURE.md, "Proton Meet natively", the Mac's media path): what the Mac has of each, the ones
// the core says to use (the person's choice is the core's, kept per account), the system's own pickers and permission
// questions, and what goes wrong, told back for the core to word. What the media do between these and the room (RNNoise
// and Opus, the voices mixed, the video codecs, the pictures for Cera Mail's window) is the bridge's
// (`cera_meet::media`); VideoToolbox's coders are MeetVideo.swift's.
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
    private let screen: MeetScreen
    private let listing: MeetListing
    /// The meeting's own ear for what the devices find and what goes wrong (`cera_meet::media::Watch`).
    private let watching = OSAllocatedUnfairLock<CallWatch?>(initialState: nil)

    init(tree: Tree) {
        log = tree.log
        audio = MeetAudio(log: tree.log)
        camera = MeetCamera(log: tree.log)
        screen = MeetScreen(log: tree.log)
        listing = MeetListing(log: tree.log)
        let tell: @Sendable (CallKind, CallTrouble?) -> Void = { [watching] kind, trouble in
            watching.withLock { $0 }?.trouble(kind: kind, trouble: trouble)
        }
        audio.tell = tell
        camera.tell = tell
        screen.tell = { [watching] report in watching.withLock { $0 }?.shared(report: report) }
    }

    func watch(watch: CallWatch) {
        watching.withLock { $0 = watch }
        listing.start(watch)
        log.notice("a meeting's devices are listed")
    }

    func unwatch() {
        listing.stop()
        watching.withLock { $0 = nil }
    }

    func start(feed: CallFeed, voiceProcessing: Bool) {
        camera.attach(feed)
        screen.attach(feed)
        audio.start(feed: feed, voiceProcessing: voiceProcessing)
        log.notice("a meeting's microphone and speakers started")
    }

    func microphone(id: String?) { audio.choose(microphone: id) }

    func speakers(id: String?) { audio.choose(speakers: id) }

    func camera(on: Bool, id: String?) {
        if on { camera.start(id: id) } else { camera.stop() }
    }

    func share(on: Bool) {
        if on {
            Task { @MainActor [screen] in screen.pick() }
        } else {
            screen.stop()
        }
    }

    func stop() {
        audio.stop()
        camera.stop()
        camera.attach(nil)
        screen.stop()
        screen.attach(nil)
        log.notice("a meeting's devices stopped")
    }
}

/// Whether the person allows Cera to use the microphone or camera: macOS asks once, under the name of the app that holds
/// the core (mac-process-model.md, section 6), with the core's usage string; a refusal is remembered by the system.
enum MeetAccess {
    /// Calls `done` with the answer, asking first where the system has never been asked. Never blocks.
    static func ask(_ media: AVMediaType, _ done: @escaping @Sendable (Bool) -> Void) {
        switch AVCaptureDevice.authorizationStatus(for: media) {
        case .authorized: done(true)
        case .notDetermined: AVCaptureDevice.requestAccess(for: media, completionHandler: done)
        default: done(false)
        }
    }
}

// MARK: Listing

/// What the Mac has of microphones, cameras and speakers, told to the meeting as it is (each kind, the devices by the
/// system's own ID and name: the core orders and words them) and again whenever one comes or goes, for as long as the
/// meeting is watched. Nothing here asks Proton anything.
final class MeetListing: @unchecked Sendable {
    private let log: Logger
    private let queue = DispatchQueue(label: "dev.hviid.Cera.meeting-devices")
    private var watch: CallWatch?
    private var observers: [NSObjectProtocol] = []
    private var listener: AudioObjectPropertyListenerBlock?
    private var pending = false

    init(log: Logger) {
        self.log = log
    }

    func start(_ watch: CallWatch) {
        queue.async { [self] in
            stopNow()
            self.watch = watch
            for name in [AVCaptureDevice.wasConnectedNotification, AVCaptureDevice.wasDisconnectedNotification] {
                observers.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) { [weak self] _ in
                    self?.changed()
                })
            }
            var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices, mScope: kAudioObjectPropertyScopeGlobal,
                                                     mElement: kAudioObjectPropertyElementMain)
            let block: AudioObjectPropertyListenerBlock = { [weak self] _, _ in self?.changed() }
            if AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &address, queue, block) == noErr {
                listener = block
            }
            report()
        }
    }

    func stop() {
        queue.async { [self] in stopNow() }
    }

    private func stopNow() {
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        if let listener {
            var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices, mScope: kAudioObjectPropertyScopeGlobal,
                                                     mElement: kAudioObjectPropertyElementMain)
            AudioObjectRemovePropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &address, queue, listener)
        }
        listener = nil
        watch = nil
        pending = false
    }

    /// A device came or went: the lists are read again once the noise of it settles.
    private func changed() {
        queue.async { [self] in
            guard watch != nil, !pending else { return }
            pending = true
            queue.asyncAfter(deadline: .now() + 0.3) { [self] in
                pending = false
                report()
            }
        }
    }

    private func report() {
        guard let watch else { return }
        let microphones = Self.microphones(), cameras = Self.cameras(), speakers = MeetCoreAudio.outputs()
        log.notice("meeting devices: \(microphones.count, privacy: .public) microphones, \(cameras.count, privacy: .public) cameras, \(speakers.count, privacy: .public) speakers")
        watch.found(kind: .microphone, devices: microphones)
        watch.found(kind: .camera, devices: cameras)
        watch.found(kind: .speakers, devices: speakers)
    }

    /// The microphones, by the ID the system gives them (the same as Core Audio's unique ID).
    static func microphones() -> [CallFound] {
        unique(AVCaptureDevice.DiscoverySession(deviceTypes: [.microphone, .external], mediaType: .audio, position: .unspecified).devices)
    }

    /// The cameras: built in, external, an iPhone as Continuity Camera, and a Desk View.
    static func cameras() -> [CallFound] {
        unique(AVCaptureDevice.DiscoverySession(deviceTypes: [.builtInWideAngleCamera, .external, .continuityCamera, .deskViewCamera],
                                                mediaType: .video, position: .unspecified).devices)
    }

    private static func unique(_ devices: [AVCaptureDevice]) -> [CallFound] {
        var seen = Set<String>()
        return devices.compactMap { device in
            guard !MeetCoreAudio.isEngineAggregate(device.uniqueID), seen.insert(device.uniqueID).inserted else { return nil }
            return CallFound(id: device.uniqueID, name: device.localizedName)
        }
    }
}

/// Core Audio's devices, by the unique ID the meeting keeps.
enum MeetCoreAudio {
    private static func all() -> [AudioDeviceID] {
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices, mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size) == noErr else { return [] }
        var ids = [AudioDeviceID](repeating: 0, count: Int(size) / MemoryLayout<AudioDeviceID>.size)
        guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &ids) == noErr else { return [] }
        return ids
    }

    private static func streams(_ device: AudioDeviceID, input: Bool) -> Bool {
        var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyStreams,
                                                 mScope: input ? kAudioDevicePropertyScopeInput : kAudioDevicePropertyScopeOutput,
                                                 mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        return AudioObjectGetPropertyDataSize(device, &address, 0, nil, &size) == noErr && size > 0
    }

    private static func text(_ device: AudioDeviceID, _ selector: AudioObjectPropertySelector) -> String? {
        var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        var value: Unmanaged<CFString>?
        var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        guard AudioObjectGetPropertyData(device, &address, 0, nil, &size, &value) == noErr, let value else { return nil }
        return value.takeRetainedValue() as String
    }

    /// The speakers and other outputs.
    static func outputs() -> [CallFound] {
        all().compactMap { device in
            guard streams(device, input: false), let name = text(device, kAudioObjectPropertyName),
                  let id = text(device, kAudioDevicePropertyDeviceUID), !isEngineAggregate(id) else { return nil }
            return CallFound(id: id, name: name)
        }
    }

    /// The private aggregate device the system's voice processing makes while the engine runs ("CADefaultDeviceAggregate-...").
    /// It is the engine's own, never a device the person can choose, so it is left out of the lists.
    static func isEngineAggregate(_ uid: String) -> Bool {
        uid.hasPrefix("CADefaultDeviceAggregate")
    }

    /// The device with this unique ID, recording (`input`) or playing; none where it is gone.
    static func device(uid: String, input: Bool) -> AudioDeviceID? {
        all().first { streams($0, input: input) && text($0, kAudioDevicePropertyDeviceUID) == uid }
    }

    /// Whether the system has a default device to record from or play to.
    static func hasDefault(input: Bool) -> Bool {
        var address = AudioObjectPropertyAddress(mSelector: input ? kAudioHardwarePropertyDefaultInputDevice : kAudioHardwarePropertyDefaultOutputDevice,
                                                 mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var device = AudioDeviceID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioDeviceID>.size)
        return AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &device) == noErr
            && device != AudioDeviceID(kAudioObjectUnknown)
    }
}

// MARK: Audio

/// The microphone and speakers: **one AVAudioEngine records and plays,** with macOS's voice processing on its input
/// node where Settings' Echo Cancellation is on, so the echo canceller hears everything the meeting plays (Vox Nubis's
/// CallAudio).
/// - The microphone: a tap on the input node, channel 0 converted to 48 kHz mono, into a ring.
/// - The speakers: an `AVAudioSourceNode` reading 48 kHz mono from a second ring into the main mixer.
/// - The pump, a thread of its own, moves 10 ms frames between the rings and the meeting every 5 ms: the render
///   callback never waits on the bridge, and the speakers' ring is kept at no more than 30 ms.
/// The devices are the ones the core says (the system's own where none): set on the engine's input and output before it
/// starts, and the engine opened again when they change or the system's configuration does (a device comes or goes,
/// the default changes). The microphone is asked of the person first (macOS's own question, in the app's name); a
/// refusal leaves the speakers working.
final class MeetAudio: @unchecked Sendable {
    /// 10 ms at 48 kHz.
    static let frame = 480
    static let speakersQueued = 3 * frame

    private let log: Logger
    private let lock = NSLock()
    private var engine: AVAudioEngine?
    private var converter: AVAudioConverter?
    /// A tap is on the engine's input node (which is not touched where the microphone is not used).
    private var tapped = false
    private var configurationObserver: NSObjectProtocol?
    private let fromMicrophone = SampleRing(capacity: 48_000)
    private let toSpeakers = SampleRing(capacity: 4_800)
    private let feed = OSAllocatedUnfairLock<CallFeed?>(initialState: nil)
    private let pumping = Atomic<Bool>(false)
    private let pumps = Atomic<Int>(0)
    private let format48 = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 1, interleaved: false)!
    /// The devices to use (none: the system's), and whether the meeting's media run.
    private var microphoneID: String?
    private var speakersID: String?
    private var running = false
    /// macOS's voice processing on the microphone (its echo cancellation), as Settings' Echo Cancellation said when the
    /// call started (the core reads it).
    private var voiceProcessing = true
    /// Each (re)opening's number, so an answer to the microphone's question that comes late is ignored.
    private var generation = 0
    /// What goes wrong with the microphone or the speakers, for the meeting.
    var tell: (@Sendable (CallKind, CallTrouble?) -> Void)?

    init(log: Logger) {
        self.log = log
    }

    func choose(microphone id: String?) {
        lock.lock()
        let changed = microphoneID != id
        microphoneID = id
        let again = changed && running
        lock.unlock()
        if again { reopen() }
    }

    func choose(speakers id: String?) {
        lock.lock()
        let changed = speakersID != id
        speakersID = id
        let again = changed && running
        lock.unlock()
        if again { reopen() }
    }

    func start(feed: CallFeed, voiceProcessing: Bool) {
        stop()
        self.feed.withLock { $0 = feed }
        lock.lock()
        running = true
        self.voiceProcessing = voiceProcessing
        lock.unlock()
        reopen()
    }

    /// Opens the engine on the devices now chosen: the microphone asked of the person first where macOS has not been
    /// asked, and recorded from only where it is allowed.
    private func reopen() {
        lock.lock()
        generation += 1
        let mine = generation
        closeEngine()
        lock.unlock()
        MeetAccess.ask(.audio) { [weak self] allowed in
            guard let self else { return }
            lock.lock()
            defer { lock.unlock() }
            guard running, generation == mine else { return }
            let recording = allowed && MeetCoreAudio.hasDefault(input: true)
            let processing = recording && voiceProcessing
            if !open(recording: recording, voiceProcessing: processing) && processing {
                // Voice processing fails on some devices only once the engine starts (the test VM's virtual one).
                log.notice("meeting audio: trying again without voice processing")
                _ = open(recording: recording, voiceProcessing: false)
            }
            if !allowed {
                tell?(.microphone, .refused)
            } else if !recording {
                tell?(.microphone, .missing)
            }
            startPump()
        }
    }

    /// One try at opening the engine, under the lock; tells how the speakers and the microphone fare.
    private func open(recording: Bool, voiceProcessing wanted: Bool) -> Bool {
        closeEngine()
        guard MeetCoreAudio.hasDefault(input: false) || speakersID != nil else {
            log.notice("meeting audio: no speakers to play on")
            tell?(.speakers, .missing)
            return false
        }
        let engine = AVAudioEngine()
        let output = engine.outputNode
        if let id = speakersID, let device = MeetCoreAudio.device(uid: id, input: false) {
            do { try output.auAudioUnit.setDeviceID(device) } catch {
                log.error("meeting audio: the speakers were not set: \(error.localizedDescription, privacy: .public)")
            }
        }
        var processing = false
        var inputFormat: AVAudioFormat?
        if recording {
            let input = engine.inputNode
            if let id = microphoneID, let device = MeetCoreAudio.device(uid: id, input: true) {
                do { try input.auAudioUnit.setDeviceID(device) } catch {
                    log.error("meeting audio: the microphone was not set: \(error.localizedDescription, privacy: .public)")
                }
            }
            if wanted {
                do {
                    try input.setVoiceProcessingEnabled(true)
                    processing = input.isVoiceProcessingEnabled
                } catch {
                    log.error("meeting audio: voice processing would not start: \(error.localizedDescription, privacy: .public)")
                }
            }
            let format = input.outputFormat(forBus: 0)
            inputFormat = format
            if format.sampleRate > 0, format.channelCount > 0,
               let mono = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: format.sampleRate, channels: 1, interleaved: false) {
                converter = format.sampleRate == 48_000 ? nil : AVAudioConverter(from: mono, to: format48)
                input.installTap(onBus: 0, bufferSize: 960, format: format) { [weak self] buffer, _ in
                    self?.recorded(buffer, mono: mono)
                }
                tapped = true
            } else {
                log.notice("meeting audio: no microphone to record from")
            }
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
            if tapped { engine.inputNode.removeTap(onBus: 0) }
            tapped = false
            converter = nil
            tell?(.speakers, .failed)
            if recording { tell?(.microphone, .failed) }
            return false
        }
        configurationObserver = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil) { [weak self] _ in
            self?.log.notice("meeting audio: the engine's configuration changed")
            self?.reopen()
        }
        self.engine = engine
        log.notice("meeting audio: the engine runs, voice processing \(processing ? "on" : "off", privacy: .public), recording \(recording ? "yes" : "no", privacy: .public)")
        tell?(.speakers, nil)
        if recording, let inputFormat, inputFormat.sampleRate > 0, inputFormat.channelCount > 0 { tell?(.microphone, nil) }
        return true
    }

    func stop() {
        pumping.store(false, ordering: .relaxed)
        feed.withLock { $0 = nil }
        lock.lock()
        defer { lock.unlock() }
        running = false
        generation += 1
        closeEngine()
    }

    /// Closes the engine, under the lock.
    private func closeEngine() {
        if let configurationObserver { NotificationCenter.default.removeObserver(configurationObserver) }
        configurationObserver = nil
        if let engine {
            if tapped { engine.inputNode.removeTap(onBus: 0) }
            engine.stop()
        }
        tapped = false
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
        let run = pumps.add(1, ordering: .relaxed).newValue
        let thread = Thread { [weak self] in
            var frame = [Float](repeating: 0, count: MeetAudio.frame)
            while let audio = self, audio.pumping.load(ordering: .relaxed), audio.pumps.load(ordering: .relaxed) == run {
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

// MARK: Camera

/// The camera the core says (the system's preferred one where none), through an `AVCaptureSession`, scaled by the
/// capture to 360 lines in its own shape, as NV12, each picture handed to the meeting as I420. It runs only while the
/// person's camera is on, and macOS's question is asked then, in the app's name (Vox Nubis's CameraCapture, without its
/// test source, which the bridge's own takes the place of).
final class MeetCamera: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate, @unchecked Sendable {
    private let log: Logger
    private let queue = DispatchQueue(label: "dev.hviid.Cera.meeting-camera", qos: .userInitiated)
    private var session: AVCaptureSession?
    private var errors: NSObjectProtocol?
    /// Each start's number, so the answer to macOS's question that comes after the camera was turned off is ignored.
    private var generation = 0
    private let feed = OSAllocatedUnfairLock<CallFeed?>(initialState: nil)
    /// What goes wrong with the camera, for the meeting.
    var tell: (@Sendable (CallKind, CallTrouble?) -> Void)?

    init(log: Logger) {
        self.log = log
    }

    func attach(_ feed: CallFeed?) {
        self.feed.withLock { $0 = feed }
    }

    /// Runs the camera with this ID (none: the system's preferred one), asking macOS first where it has not been asked.
    func start(id: String?) {
        queue.async { [self] in
            stopNow()
            generation += 1
            let mine = generation
            MeetAccess.ask(.video) { [self] allowed in
                queue.async { [self] in
                    guard generation == mine else { return }
                    guard allowed else {
                        log.notice("meeting camera: not allowed")
                        tell?(.camera, .refused)
                        return
                    }
                    run(id: id)
                }
            }
        }
    }

    private func run(id: String?) {
        let device = id.flatMap { AVCaptureDevice(uniqueID: $0) } ?? AVCaptureDevice.systemPreferredCamera ?? AVCaptureDevice.default(for: .video)
        guard let device else {
            log.notice("meeting camera: this Mac has none")
            tell?(.camera, .missing)
            return
        }
        guard let input = try? AVCaptureDeviceInput(device: device) else {
            log.error("meeting camera: it cannot be opened")
            tell?(.camera, .failed)
            return
        }
        let session = AVCaptureSession()
        session.beginConfiguration()
        guard session.canAddInput(input) else {
            session.commitConfiguration()
            log.error("meeting camera: it cannot be used")
            tell?(.camera, .failed)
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
        // A camera that stops by itself (unplugged, taken by another app) is told, once.
        errors = NotificationCenter.default.addObserver(forName: AVCaptureSession.runtimeErrorNotification, object: session, queue: nil) { [weak self] _ in
            self?.log.error("meeting camera: the session stopped")
            self?.tell?(.camera, .failed)
        }
        session.startRunning()
        self.session = session
        log.notice("meeting camera: started at \(width, privacy: .public)x\(height, privacy: .public)")
        tell?(.camera, nil)
    }

    func stop() {
        queue.async { [self] in
            stopNow()
            generation += 1
            tell?(.camera, nil)
        }
    }

    private func stopNow() {
        if let errors { NotificationCenter.default.removeObserver(errors) }
        errors = nil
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
