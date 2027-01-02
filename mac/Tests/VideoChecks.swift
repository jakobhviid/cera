// Meet's video coders (mac/check.py, `video`): pictures between I420 and NV12 and back unchanged; H.264 through
// VideoToolbox, a few test pictures encoded and decoded again at their size, the parameter sets on the keyframe, each
// rung said (software, and the media engine where the Mac has one); VP9 on the media engine where the Mac has the
// supplemental decoder, the probe's 128x96 keyframe decoded with its `vpcC` record, and none asked for in software
// (libvpx's, in the bridge). The probe and the choice are the bridge's, tested in Rust.
// From Vox Nubis's VideoChecks.swift (MIT, Jakob Hviid).
import CoreVideo
import Foundation
import VideoToolbox

nonisolated(unsafe) var failures = 0
func expect(_ condition: Bool, _ what: String) {
    if !condition {
        failures += 1
        print("FAIL: \(what)")
    }
}

/// A test picture in I420: a luma ramp that moves with `index`, grey chroma.
func testPicture(width: Int, height: Int, index: Int) -> ToolboxPicture {
    var data = Data(count: width * height * 3 / 2)
    for row in 0..<height {
        for column in 0..<width { data[row * width + column] = UInt8(16 + (column + row + index * 8) % 220) }
    }
    for at in width * height..<data.count { data[at] = 128 }
    return ToolboxPicture(width: width, height: height, data: data)
}

/// The probe's VP9 keyframe (cera_call::video::probe, 128x96, black, as libvpx wrote it) and its `vpcC` record
/// (cera_call::codecs::Vp9Format::vpcc, tested in Rust).
let vp9Keyframe = Data([0x82, 0x49, 0x83, 0x42, 0x20, 0x07, 0xf0, 0x05, 0xf6, 0x00, 0x38, 0x24, 0x1c, 0x18, 0x42, 0x00, 0x00, 0x30,
                        0x60, 0x00, 0x00, 0x67, 0x3f, 0xff, 0xff, 0x59, 0xaf, 0x11, 0x3b, 0xb8, 0xa6, 0xd8, 0x80])
let vp9Record = Data([1, 0, 0, 0, 0, 10, 0x82, 6, 6, 6, 0, 0])

@main
struct VideoChecks {
    static func main() {
        let picture = testPicture(width: 320, height: 240, index: 3)
        if let buffer = PixelBuffers.nv12(picture), let back = PixelBuffers.i420(buffer) {
            expect(CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, "the pixel buffer is 420v")
            expect(back.width == 320 && back.height == 240, "the picture keeps its size: \(back.width)x\(back.height)")
            expect(back.data == picture.data, "the picture comes back unchanged")
        } else {
            expect(false, "the picture goes to NV12 and back")
        }

        // H.264 through VideoToolbox, each rung said.
        for hardware in [false, true] {
            let encoder = ToolboxEncoder(width: 320, height: 240, kbps: 400, fps: 15, hardware: hardware)
            let decoder = ToolboxDecoder(codec: .h264, hardware: hardware)
            print("video: H.264 \(hardware ? "on the media engine" : "in software"): encoder \(encoder != nil), decoder \(decoder != nil)")
        }
        let encoder = ToolboxEncoder(width: 320, height: 240, kbps: 400, fps: 15, hardware: true)
            ?? ToolboxEncoder(width: 320, height: 240, kbps: 400, fps: 15, hardware: false)
        let decoder = ToolboxDecoder(codec: .h264, hardware: true) ?? ToolboxDecoder(codec: .h264, hardware: false)
        if let encoder, let decoder {
            var decoded: [ToolboxPicture] = []
            var sets: [Data] = []
            do {
                for index in 0..<10 {
                    for sample in try encoder.encode(testPicture(width: 320, height: 240, index: index), keyframe: index == 0) {
                        if sample.keyframe { sets = sample.parameterSets }
                        decoded += try decoder.decode(sample.data, described: sample.parameterSets, width: 0, height: 0)
                    }
                }
            } catch {
                expect(false, "H.264 encodes and decodes: \(error)")
            }
            expect(sets.count >= 2, "the keyframe carries its SPS and PPS: \(sets.count)")
            expect(decoded.count >= 8, "most pictures come back: \(decoded.count) of 10")
            expect(decoded.allSatisfy { $0.width == 320 && $0.height == 240 }, "the decoded pictures have the encoded size")
            print("video: H.264 encoded on the media engine \(encoder.onEngine), decoded on it \(decoder.onEngine); \(decoded.count) pictures")
        } else {
            expect(false, "VideoToolbox makes an H.264 encoder and decoder")
        }

        // VP9: on the media engine or not at all.
        expect(ToolboxDecoder(codec: .vp9, hardware: false) == nil, "VP9 in software is libvpx's, not VideoToolbox's")
        if let vp9 = ToolboxDecoder(codec: .vp9, hardware: true) {
            do {
                let pictures = try vp9.decode(vp9Keyframe, described: [vp9Record], width: 128, height: 96)
                expect(pictures.first.map { ($0.width, $0.height) == (128, 96) } ?? false, "the VP9 keyframe decodes at 128x96: \(pictures.map { "\($0.width)x\($0.height)" })")
                print("video: VP9 decoded on the media engine \(vp9.onEngine)")
            } catch {
                expect(false, "the media engine's VP9 decoder decodes the probe's keyframe: \(error)")
            }
        } else {
            print("video: VP9: no decoder on the media engine here (libvpx decodes it)")
        }

        print(failures == 0 ? "video: all checks passed" : "video: \(failures) failed")
        exit(failures == 0 ? 0 : 1)
    }
}
