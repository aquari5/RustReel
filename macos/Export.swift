@preconcurrency import AVFoundation
import Foundation

// The original MP4 is always retained. Only full-length, verified exports may
// become the file offered on the clipboard.
enum ShareCopy {
  // Preserve the original AAC packets when every track fits the reserved
  // audio budget. Unsupported layouts and missing metadata use the encoder.
  private static func audioHints(_ tracks: [AVAssetTrack]) async -> [CMFormatDescription]? {
    guard !tracks.isEmpty else { return nil }
    var hints: [CMFormatDescription] = []
    for track in tracks {
      guard let formats = try? await track.load(.formatDescriptions), formats.count == 1,
        let format = formats.first, CMFormatDescriptionGetMediaSubType(format) == kAudioFormatMPEG4AAC,
        let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee,
        [1, 2].contains(asbd.mChannelsPerFrame), [44100, 48000].contains(asbd.mSampleRate),
        let rate = try? await track.load(.estimatedDataRate), rate > 0, rate <= 128_000
      else { return nil }
      hints.append(format)
    }
    return hints
  }

  static func sized(_ source: URL, bytes: UInt64) async throws -> URL {
    let asset = AVURLAsset(url: source)
    let duration = try await asset.load(.duration).seconds
    guard duration > 0 && duration.isFinite,
      let video = try await asset.loadTracks(withMediaType: .video).first
    else { throw Failure("No video track found") }
    let sound = try await asset.loadTracks(withMediaType: .audio)
    let audioRate = UInt32(sound.count) * 128_000
    let dimensions = try await video.load(.naturalSize)
    var hints = await audioHints(sound)
    for pass: UInt32 in 0...1 {
      let rate = rr_bitrate(bytes, UInt64((duration * 1000).rounded(.up)), audioRate, pass)
      if rate == 0 { break }
      let maxEdge: UInt32 =
        rate < 350000 ? 640 : rate < 900000 ? 960 : rate < 2_100_000 ? 1280 : 1920
      let size = rr_size(UInt32(dimensions.width), UInt32(dimensions.height), maxEdge)
      let folder = source.deletingLastPathComponent()
      let pending = folder.appendingPathComponent("Share-" + UUID().uuidString + ".partial.mp4")
      let final = source.deletingPathExtension().appendingPathExtension("share.mp4")
      defer { try? FileManager.default.removeItem(at: pending) }
      func encode(_ formats: [CMFormatDescription]?) async throws {
        let pipe = try Transcoder(
          asset: asset, video: video, audio: sound, hints: formats, output: pending,
          width: Int(size >> 32), height: Int(size & 0xffff_ffff), bitrate: Int(rate))
        try await pipe.run()
      }
      do {
        try await encode(hints)
      } catch {
        // A codec may reject a particular stream even with a valid hint.
        guard hints != nil else { throw error }
        hints = nil
        if FileManager.default.fileExists(atPath: pending.path) {
          try FileManager.default.removeItem(at: pending)
        }
        try await encode(nil)
      }
      let actual = try pending.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
      guard actual > 0 && actual <= bytes && rr_check(pending.path) else { continue }
      let saved = AVURLAsset(url: pending)
      let savedDuration = try await saved.load(.duration).seconds
      let tracks = try await saved.loadTracks(withMediaType: .audio)
      let picture = try await saved.loadTracks(withMediaType: .video)
      guard abs(savedDuration - duration) < 0.15 && tracks.count == sound.count && !picture.isEmpty
      else { continue }
      try FileManager.default.moveItem(at: pending, to: final)
      return final
    }
    throw Failure("The clip could not fit the limit. The original is in Recordings.")
  }
}

private final class Transcoder: @unchecked Sendable {
  private let reader: AVAssetReader
  private let writer: AVAssetWriter
  private var pairs: [(AVAssetReaderOutput, AVAssetWriterInput)] = []
  private let queue = DispatchQueue(label: "rustreel.share")
  private var complete: Set<Int> = []
  private var resolve: CheckedContinuation<Void, Error>?
  init(
    asset: AVAsset, video: AVAssetTrack, audio: [AVAssetTrack], hints: [CMFormatDescription]?,
    output: URL, width: Int,
    height: Int, bitrate: Int
  ) throws {
    reader = try AVAssetReader(asset: asset)
    writer = try AVAssetWriter(outputURL: output, fileType: .mp4)
    writer.shouldOptimizeForNetworkUse = false
    writer.directoryForTemporaryFiles = output.deletingLastPathComponent()
    let image = AVAssetReaderTrackOutput(
      track: video,
      outputSettings: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
      ])
    let target = AVAssetWriterInput(
      mediaType: .video,
      outputSettings: [
        AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: width, AVVideoHeightKey: height,
        AVVideoScalingModeKey: AVVideoScalingModeResizeAspect,
        AVVideoCompressionPropertiesKey: [
          AVVideoAverageBitRateKey: bitrate, AVVideoMaxKeyFrameIntervalKey: 90,
        ],
      ])
    pairs.append((image, target))
    for (index, track) in audio.enumerated() {
      if let hints {
        let source = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
        let copy = AVAssetWriterInput(
          mediaType: .audio, outputSettings: nil, sourceFormatHint: hints[index])
        pairs.append((source, copy))
        continue
      }
      let sound = AVAssetReaderTrackOutput(
        track: track, outputSettings: [AVFormatIDKey: kAudioFormatLinearPCM])
      let audioTarget = AVAssetWriterInput(
        mediaType: .audio,
        outputSettings: [
          AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 48000, AVNumberOfChannelsKey: 2,
          AVEncoderBitRateKey: 128000,
        ])
      pairs.append((sound, audioTarget))
    }
    for (src, dst) in pairs {
      guard reader.canAdd(src), writer.canAdd(dst) else { throw Failure("Codec unavailable") }
      src.alwaysCopiesSampleData = false
      reader.add(src)
      writer.add(dst)
    }
  }
  func run() async throws {
    guard writer.startWriting() else {
      throw writer.error ?? Failure("Could not start the export")
    }
    guard reader.startReading() else {
      writer.cancelWriting()
      throw reader.error ?? Failure("Could not read the MP4")
    }
    writer.startSession(atSourceTime: .zero)
    try await withCheckedThrowingContinuation { (completion: CheckedContinuation<Void, Error>) in
      resolve = completion
      for i in pairs.indices {
        pairs[i].1.requestMediaDataWhenReady(on: queue) { [self] in pump(i) }
      }
    }
  }
  private func pump(_ index: Int) {
    guard resolve != nil, !complete.contains(index) else { return }
    let (src, dst) = pairs[index]
    while dst.isReadyForMoreMediaData {
      guard let sample = src.copyNextSampleBuffer() else {
        dst.markAsFinished()
        complete.insert(index)
        if reader.status == .failed {
          reject()
          return
        }
        if complete.count == pairs.count {
          writer.finishWriting { [self] in
            queue.async { [self] in
              let cb = resolve
              resolve = nil
              if writer.status == .completed {
                cb?.resume()
              } else {
                cb?.resume(throwing: writer.error ?? Failure("Export failed"))
              }
              pairs.removeAll()
            }
          }
        }
        return
      }
      if !dst.append(sample) {
        reject()
        return
      }
    }
    if writer.status == .failed { reject() }
  }
  private func reject() {
    let cb = resolve
    resolve = nil
    let error = writer.error ?? reader.error ?? Failure("Encoding failed")
    reader.cancelReading()
    writer.cancelWriting()
    pairs.removeAll()
    cb?.resume(throwing: error)
  }
}
