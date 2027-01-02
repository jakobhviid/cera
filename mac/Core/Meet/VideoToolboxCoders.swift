// VideoToolbox's encoders and decoders for Proton Meet's video on the Mac (ARCHITECTURE.md, "Proton Meet natively",
// the Mac's encoders and decoders): H.264 both ways, on the media engine where the Mac has one, else in software; VP9
// decoded on the media engine alone (the system's supplemental VP9 decoder, D-0141), libvpx in the bridge decoding it
// where the Mac has none. The bridge probes them as a meeting opens and chooses the codecs (`MeetCodecs`); this file
// only makes and runs the sessions. Pictures cross as I420 both ways (`PixelBuffers`).
//
// Nothing here knows the bridge, so mac/check.py compiles it alone with its check (Tests/VideoChecks.swift);
// `MeetVideo.swift` hands these to the bridge.
//
// Adapted from Vox Nubis's VideoToolboxCoders.swift (MIT, Jakob Hviid; mac/Core/Meet/NOTICE.md): the VP9 decoder
// added, the types the bridge's made local.
import CoreMedia
import CoreVideo
import Foundation
import VideoToolbox

/// A picture in I420 (planar YUV 4:2:0, BT.601 limited range), rows packed, even sides.
struct ToolboxPicture: Equatable {
    var width: Int
    var height: Int
    var data: Data
}

/// One encoded frame: for H.264, AVCC (each NAL unit after its four-byte length), a keyframe's parameter sets beside it.
struct ToolboxSample {
    var data: Data
    var keyframe: Bool
    var parameterSets: [Data]
}

struct ToolboxFailure: Error, CustomStringConvertible {
    var description: String
    init(_ description: String) { self.description = description }
}

/// The codecs VideoToolbox runs here.
enum ToolboxCodec {
    case h264
    case vp9

    var type: CMVideoCodecType {
        switch self {
        case .h264: kCMVideoCodecType_H264
        // 'vp09'
        case .vp9: 0x7670_3039
        }
    }
}

/// What a VideoToolbox callback gives, gathered while the call that asked waits for it.
private final class Gathered<Value>: @unchecked Sendable {
    var values: [Value] = []
    var status: OSStatus = noErr
}

/// An H.264 encoder for calls: real time, constant bit rate, the constrained baseline profile (which every browser
/// decodes), no frames reordered or held back, a keyframe at least every two seconds. Each picture is encoded and
/// waited for (`CompleteFrames`), so a frame comes out of the call that put it in.
final class ToolboxEncoder: @unchecked Sendable {
    private let session: VTCompressionSession
    private let width: Int32
    private let height: Int32
    private let fps: Int32
    /// Whether the session encodes on the media engine.
    let onEngine: Bool
    private let lock = NSLock()
    private var index: Int64 = 0

    init?(width: Int32, height: Int32, kbps: Int, fps: Int32, hardware: Bool) {
        var specification: [CFString: Any] = [kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder: hardware]
        if hardware { specification[kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder] = true }
        let source: [CFString: Any] = [kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
                                       kCVPixelBufferWidthKey: width, kCVPixelBufferHeightKey: height,
                                       kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary]
        var made: VTCompressionSession?
        let status = VTCompressionSessionCreate(allocator: nil, width: width, height: height, codecType: kCMVideoCodecType_H264,
                                                encoderSpecification: specification as CFDictionary,
                                                imageBufferAttributes: source as CFDictionary, compressedDataAllocator: nil,
                                                outputCallback: nil, refcon: nil, compressionSessionOut: &made)
        guard status == noErr, let made else { return nil }
        let properties: [CFString: Any] = [
            kVTCompressionPropertyKey_RealTime: true,
            kVTCompressionPropertyKey_ProfileLevel: kVTProfileLevel_H264_ConstrainedBaseline_AutoLevel,
            kVTCompressionPropertyKey_AllowFrameReordering: false,
            kVTCompressionPropertyKey_AverageBitRate: kbps * 1000,
            kVTCompressionPropertyKey_ExpectedFrameRate: fps,
            kVTCompressionPropertyKey_MaxKeyFrameInterval: fps * 2,
            kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration: 2,
        ]
        for (key, value) in properties where VTSessionSetProperty(made, key: key, value: value as CFTypeRef) != noErr {
            // The constrained baseline profile is a must (every browser decodes it); the rest are wishes.
            if key == kVTCompressionPropertyKey_ProfileLevel {
                VTCompressionSessionInvalidate(made)
                return nil
            }
        }
        VTCompressionSessionPrepareToEncodeFrames(made)
        session = made
        self.width = width
        self.height = height
        self.fps = fps
        onEngine = sessionFlag(made, kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder) ?? false
    }

    deinit {
        VTCompressionSessionInvalidate(session)
    }

    func encode(_ picture: ToolboxPicture, keyframe: Bool) throws -> [ToolboxSample] {
        lock.lock()
        defer { lock.unlock() }
        guard picture.width == Int(width), picture.height == Int(height) else {
            throw ToolboxFailure("a picture of \(picture.width)x\(picture.height) for an encoder of \(width)x\(height)")
        }
        guard let buffer = PixelBuffers.nv12(picture, pool: VTCompressionSessionGetPixelBufferPool(session)) else {
            throw ToolboxFailure("no pixel buffer")
        }
        let time = CMTime(value: index, timescale: fps)
        index += 1
        let gathered = Gathered<ToolboxSample>()
        let options = keyframe ? [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary : nil
        let status = VTCompressionSessionEncodeFrame(session, imageBuffer: buffer, presentationTimeStamp: time,
                                                     duration: CMTime(value: 1, timescale: fps), frameProperties: options,
                                                     infoFlagsOut: nil) { status, _, sample in
            guard status == noErr else {
                gathered.status = status
                return
            }
            if let sample, let encoded = Self.encoded(sample) { gathered.values.append(encoded) }
        }
        guard status == noErr else { throw ToolboxFailure("VTCompressionSessionEncodeFrame \(status)") }
        VTCompressionSessionCompleteFrames(session, untilPresentationTimeStamp: time)
        guard gathered.status == noErr else { throw ToolboxFailure("the encoder answered \(gathered.status)") }
        return gathered.values
    }

    func setBitrate(kbps: Int) -> Bool {
        VTSessionSetProperty(session, key: kVTCompressionPropertyKey_AverageBitRate, value: NSNumber(value: kbps * 1000)) == noErr
    }

    /// An encoded sample as the bridge takes it: AVCC, a keyframe's parameter sets beside it.
    private static func encoded(_ sample: CMSampleBuffer) -> ToolboxSample? {
        guard let block = CMSampleBufferGetDataBuffer(sample) else { return nil }
        let length = CMBlockBufferGetDataLength(block)
        var data = Data(count: length)
        let copied = data.withUnsafeMutableBytes { bytes in
            CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: length, destination: bytes.baseAddress!)
        }
        guard copied == noErr else { return nil }
        var keyframe = true
        if let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[CFString: Any]],
           let first = attachments.first {
            keyframe = !((first[kCMSampleAttachmentKey_NotSync] as? Bool) ?? false)
        }
        var sets: [Data] = []
        if keyframe, let format = CMSampleBufferGetFormatDescription(sample) {
            var count = 0
            CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, parameterSetIndex: 0, parameterSetPointerOut: nil,
                                                               parameterSetSizeOut: nil, parameterSetCountOut: &count,
                                                               nalUnitHeaderLengthOut: nil)
            for index in 0..<count {
                var pointer: UnsafePointer<UInt8>?
                var size = 0
                if CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, parameterSetIndex: index, parameterSetPointerOut: &pointer,
                                                                      parameterSetSizeOut: &size, parameterSetCountOut: nil,
                                                                      nalUnitHeaderLengthOut: nil) == noErr, let pointer {
                    sets.append(Data(bytes: pointer, count: size))
                }
            }
        }
        return ToolboxSample(data: data, keyframe: keyframe, parameterSets: sets)
    }
}

/// A decoder for H.264 or VP9: the stream's format from what its keyframes carry (H.264's parameter sets; VP9's
/// `vpcC` record and size, read by the bridge from the keyframe's header), the session made again when it changes,
/// each frame decoded synchronously to NV12 and handed back as I420.
final class ToolboxDecoder: @unchecked Sendable {
    private let codec: ToolboxCodec
    private let wantsEngine: Bool
    private let lock = NSLock()
    private var session: VTDecompressionSession?
    private var format: CMVideoFormatDescription?
    private var described: [Data] = []
    private var size: (Int32, Int32) = (0, 0)
    private var engine: Bool

    /// None where it cannot be had: VP9 other than on the media engine (libvpx decodes it in software), or on the
    /// media engine where the Mac has no such decoder.
    init?(codec: ToolboxCodec, hardware: Bool) {
        if codec == .vp9 {
            guard hardware else { return nil }
            VTRegisterSupplementalVideoDecoderIfAvailable(codec.type)
        }
        if hardware && !VTIsHardwareDecodeSupported(codec.type) { return nil }
        self.codec = codec
        wantsEngine = hardware
        engine = hardware
    }

    deinit {
        if let session { VTDecompressionSessionInvalidate(session) }
    }

    /// Whether it decodes on the media engine (as asked, until a session says otherwise).
    var onEngine: Bool {
        lock.lock()
        defer { lock.unlock() }
        return engine
    }

    /// Decodes one frame: H.264 as AVCC with the parameter sets it carried, VP9 as sent with a keyframe's `vpcC` record
    /// (as `described`) and size.
    func decode(_ sample: Data, described: [Data], width: Int32, height: Int32) throws -> [ToolboxPicture] {
        lock.lock()
        defer { lock.unlock() }
        if !described.isEmpty && (described != self.described || (codec == .vp9 && (width, height) != size)) {
            try remake(described, width: width, height: height)
        }
        guard let session, let format else { throw ToolboxFailure("no keyframe yet") }
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: sample.count, blockAllocator: nil,
                                                 customBlockSource: nil, offsetToData: 0, dataLength: sample.count, flags: 0,
                                                 blockBufferOut: &block) == noErr, let block else {
            throw ToolboxFailure("no block buffer")
        }
        _ = sample.withUnsafeBytes { bytes in
            CMBlockBufferReplaceDataBytes(with: bytes.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: sample.count)
        }
        var buffer: CMSampleBuffer?
        var length = sample.count
        guard CMSampleBufferCreateReady(allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1,
                                        sampleTimingEntryCount: 0, sampleTimingArray: nil, sampleSizeEntryCount: 1,
                                        sampleSizeArray: &length, sampleBufferOut: &buffer) == noErr, let buffer else {
            throw ToolboxFailure("no sample buffer")
        }
        let gathered = Gathered<ToolboxPicture>()
        let status = VTDecompressionSessionDecodeFrame(session, sampleBuffer: buffer, flags: [], infoFlagsOut: nil) { status, _, image, _, _ in
            guard status == noErr else {
                gathered.status = status
                return
            }
            if let image, let picture = PixelBuffers.i420(image) { gathered.values.append(picture) }
        }
        VTDecompressionSessionWaitForAsynchronousFrames(session)
        guard status == noErr, gathered.status == noErr else {
            throw ToolboxFailure("the decoder answered \(status == noErr ? gathered.status : status)")
        }
        return gathered.values
    }

    private func remake(_ described: [Data], width: Int32, height: Int32) throws {
        if let session { VTDecompressionSessionInvalidate(session) }
        session = nil
        format = nil
        var made: CMFormatDescription?
        switch codec {
        case .h264:
            let pointers = described.map { set in
                let pointer = UnsafeMutablePointer<UInt8>.allocate(capacity: set.count)
                set.copyBytes(to: pointer, count: set.count)
                return UnsafePointer(pointer)
            }
            defer { pointers.forEach { UnsafeMutablePointer(mutating: $0).deallocate() } }
            guard CMVideoFormatDescriptionCreateFromH264ParameterSets(allocator: nil, parameterSetCount: pointers.count,
                                                                      parameterSetPointers: pointers, parameterSetSizes: described.map(\.count),
                                                                      nalUnitHeaderLength: 4, formatDescriptionOut: &made) == noErr else {
                throw ToolboxFailure("parameter sets VideoToolbox does not take")
            }
        case .vp9:
            guard width > 0, height > 0, let record = described.first else { throw ToolboxFailure("a VP9 keyframe without its size") }
            // The stream's configuration as an MP4 sample description's `vpcC` box, as the supplemental decoder takes it.
            let atoms: [CFString: Any] = ["vpcC" as CFString: record as CFData]
            let extensions: [CFString: Any] = [kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms: atoms as CFDictionary]
            guard CMVideoFormatDescriptionCreate(allocator: nil, codecType: codec.type, width: width, height: height,
                                                 extensions: extensions as CFDictionary, formatDescriptionOut: &made) == noErr else {
                throw ToolboxFailure("a VP9 format VideoToolbox does not take")
            }
        }
        guard let made else { throw ToolboxFailure("no format") }
        let specification: [CFString: Any] = wantsEngine
            ? [kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder: true]
            : [kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder: false]
        let destination: [CFString: Any] = [kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange]
        var decompression: VTDecompressionSession?
        let status = VTDecompressionSessionCreate(allocator: nil, formatDescription: made, decoderSpecification: specification as CFDictionary,
                                                  imageBufferAttributes: destination as CFDictionary, outputCallback: nil,
                                                  decompressionSessionOut: &decompression)
        guard status == noErr, let decompression else { throw ToolboxFailure("VTDecompressionSessionCreate \(status)") }
        engine = sessionFlag(decompression, kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder) ?? wantsEngine
        session = decompression
        format = made
        self.described = described
        size = (width, height)
    }
}

/// A session's Boolean property: VideoToolbox copies it out retained, and the variable owns it.
private func sessionFlag(_ session: VTSession, _ key: CFString) -> Bool? {
    var value: CFBoolean?
    let status = withUnsafeMutablePointer(to: &value) { VTSessionCopyProperty(session, key: key, allocator: nil, valueOut: $0) }
    guard status == noErr, let value else { return nil }
    return CFBooleanGetValue(value)
}

/// Pictures between the call's I420 and Core Video's NV12 (`420v`, BT.601 limited range, as VP8's colours are).
enum PixelBuffers {
    /// An I420 picture as an NV12 pixel buffer, from `pool` where given, tagged BT.601 so it is drawn in its colours.
    static func nv12(_ picture: ToolboxPicture, pool: CVPixelBufferPool? = nil) -> CVPixelBuffer? {
        let width = picture.width
        let height = picture.height
        guard width > 0, height > 0, picture.data.count >= width * height * 3 / 2 else { return nil }
        var made: CVPixelBuffer?
        if let pool {
            CVPixelBufferPoolCreatePixelBuffer(nil, pool, &made)
        } else {
            let attributes: [CFString: Any] = [kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary]
            CVPixelBufferCreate(nil, width, height, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, attributes as CFDictionary, &made)
        }
        guard let buffer = made, CVPixelBufferGetWidth(buffer) == width, CVPixelBufferGetHeight(buffer) == height else { return nil }
        CVPixelBufferLockBaseAddress(buffer, [])
        defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
        guard let luma = CVPixelBufferGetBaseAddressOfPlane(buffer, 0)?.assumingMemoryBound(to: UInt8.self),
              let chroma = CVPixelBufferGetBaseAddressOfPlane(buffer, 1)?.assumingMemoryBound(to: UInt8.self) else { return nil }
        let lumaStride = CVPixelBufferGetBytesPerRowOfPlane(buffer, 0)
        let chromaStride = CVPixelBufferGetBytesPerRowOfPlane(buffer, 1)
        picture.data.withUnsafeBytes { raw in
            let source = raw.bindMemory(to: UInt8.self).baseAddress!
            for row in 0..<height {
                (luma + row * lumaStride).update(from: source + row * width, count: width)
            }
            let half = width / 2
            let u = source + width * height
            let v = u + half * (height / 2)
            for row in 0..<height / 2 {
                let line = chroma + row * chromaStride
                let uRow = u + row * half
                let vRow = v + row * half
                for column in 0..<half {
                    line[column * 2] = uRow[column]
                    line[column * 2 + 1] = vRow[column]
                }
            }
        }
        tagBT601(buffer)
        return buffer
    }

    /// A pixel buffer (NV12, video or full range) as I420, its size made even; nil for another format.
    static func i420(_ buffer: CVPixelBuffer) -> ToolboxPicture? {
        let format = CVPixelBufferGetPixelFormatType(buffer)
        guard format == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange || format == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange else { return nil }
        let width = CVPixelBufferGetWidth(buffer) & ~1
        let height = CVPixelBufferGetHeight(buffer) & ~1
        guard width > 0, height > 0 else { return nil }
        CVPixelBufferLockBaseAddress(buffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        guard let luma = CVPixelBufferGetBaseAddressOfPlane(buffer, 0)?.assumingMemoryBound(to: UInt8.self),
              let chroma = CVPixelBufferGetBaseAddressOfPlane(buffer, 1)?.assumingMemoryBound(to: UInt8.self) else { return nil }
        let lumaStride = CVPixelBufferGetBytesPerRowOfPlane(buffer, 0)
        let chromaStride = CVPixelBufferGetBytesPerRowOfPlane(buffer, 1)
        let half = width / 2
        var data = Data(count: width * height * 3 / 2)
        data.withUnsafeMutableBytes { raw in
            let out = raw.bindMemory(to: UInt8.self).baseAddress!
            for row in 0..<height {
                (out + row * width).update(from: luma + row * lumaStride, count: width)
            }
            let u = out + width * height
            let v = u + half * (height / 2)
            for row in 0..<height / 2 {
                let line = chroma + row * chromaStride
                for column in 0..<half {
                    u[row * half + column] = line[column * 2]
                    v[row * half + column] = line[column * 2 + 1]
                }
            }
            // Full range (a camera's `420f`) to the video range the call's codecs carry.
            if format == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange {
                for index in 0..<width * height { out[index] = UInt8(16 + (Int(out[index]) * 219 + 127) / 255) }
                for index in width * height..<width * height * 3 / 2 { out[index] = UInt8(16 + (Int(out[index]) * 224 + 127) / 255) }
            }
        }
        return ToolboxPicture(width: width, height: height, data: data)
    }

    /// BT.601's matrix with BT.709's primaries and transfer, the colours the call's pictures are in (VP8's, RFC 6386).
    static func tagBT601(_ buffer: CVPixelBuffer) {
        CVBufferSetAttachment(buffer, kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_601_4, .shouldPropagate)
        CVBufferSetAttachment(buffer, kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_ITU_R_709_2, .shouldPropagate)
        CVBufferSetAttachment(buffer, kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_ITU_R_709_2, .shouldPropagate)
    }
}
