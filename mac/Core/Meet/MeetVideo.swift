// VideoToolbox's coders (VideoToolboxCoders.swift) handed to the bridge (cera-bridge's `PlatformVideo`): what the Mac
// may encode and decode, and each session made as asked. What is tried, chosen and framed is the bridge's
// (`shared/cera-bridge/src/video.rs`): its probe runs as the first meeting opens, and the call takes its result.
//
// Adapted from Vox Nubis's VideoToolboxCoders.swift, `MacVideo` (MIT, Jakob Hviid; mac/Core/Meet/NOTICE.md).
import CeraCoreBridge
import Foundation

final class MeetVideo: PlatformVideo, @unchecked Sendable {
    /// H.264; VP8 and VP9 are libvpx's in the bridge, and Apple has no encoder for either.
    func encoders() -> [VideoKind] { [.h264] }
    /// H.264, and VP9 on the media engine where the Mac has it.
    func decoders() -> [VideoKind] { [.h264, .vp9] }

    func makeEncoder(codec: VideoKind, width: UInt32, height: UInt32, bitrateKbps: UInt32, fps: UInt32, hardware: Bool) -> (any PlatformEncoder)? {
        guard codec == .h264,
              let made = ToolboxEncoder(width: Int32(width), height: Int32(height), kbps: Int(bitrateKbps), fps: Int32(max(1, fps)), hardware: hardware)
        else { return nil }
        return MeetEncoder(made)
    }

    func makeDecoder(codec: VideoKind, hardware: Bool) -> (any PlatformDecoder)? {
        let kind: ToolboxCodec
        switch codec {
        case .h264: kind = .h264
        case .vp9: kind = .vp9
        default: return nil
        }
        return ToolboxDecoder(codec: kind, hardware: hardware).map(MeetDecoder.init)
    }
}

final class MeetEncoder: PlatformEncoder, @unchecked Sendable {
    private let inner: ToolboxEncoder

    init(_ inner: ToolboxEncoder) {
        self.inner = inner
    }

    func name() -> String { "VideoToolbox" }
    func hardware() -> Bool { inner.onEngine }

    func encode(picture: VideoPicture, keyframe: Bool) throws -> [EncodedSample] {
        let made = ToolboxPicture(width: Int(picture.width), height: Int(picture.height), data: picture.data)
        do {
            return try inner.encode(made, keyframe: keyframe).map {
                EncodedSample(data: $0.data, keyframe: $0.keyframe, parameterSets: $0.parameterSets)
            }
        } catch {
            throw VideoFailure.Failed(reason: "\(error)")
        }
    }

    func setBitrate(kbps: UInt32) -> Bool { inner.setBitrate(kbps: Int(kbps)) }
}

final class MeetDecoder: PlatformDecoder, @unchecked Sendable {
    private let inner: ToolboxDecoder

    init(_ inner: ToolboxDecoder) {
        self.inner = inner
    }

    func name() -> String { "VideoToolbox" }
    func hardware() -> Bool { inner.onEngine }

    func decode(sample: Data, format: SampleFormat) throws -> [VideoPicture] {
        do {
            return try inner.decode(sample, described: format.parameterSets, width: Int32(format.width), height: Int32(format.height)).map {
                VideoPicture(width: UInt32($0.width), height: UInt32($0.height), data: $0.data)
            }
        } catch {
            throw VideoFailure.Failed(reason: "\(error)")
        }
    }
}
