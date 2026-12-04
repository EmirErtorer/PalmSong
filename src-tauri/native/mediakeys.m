// PalmSong's own songs in Control Center and on the media keys (see
// `src/media.rs`). Linked into the app.

#import <AppKit/AppKit.h>
#import <MediaPlayer/MediaPlayer.h>

typedef void (*KeyPressed)(int what, double value);
enum { Play, Pause, Toggle, Next, Prev, Seek };

static KeyPressed pressed;
static NSString *coverPath;
static MPMediaItemArtwork *cover;

static NSString *text(const char *s) {
    return s ? [NSString stringWithUTF8String:s] : nil;
}

static void enable(BOOL on) {
    MPRemoteCommandCenter *c = MPRemoteCommandCenter.sharedCommandCenter;
    for (MPRemoteCommand *k in @[ c.playCommand, c.pauseCommand, c.togglePlayPauseCommand, c.nextTrackCommand,
                                  c.previousTrackCommand, c.changePlaybackPositionCommand ])
        k.enabled = on;
}

static void answer(MPRemoteCommand *c, int what) {
    [c addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *e) {
        BOOL seek = [e isKindOfClass:MPChangePlaybackPositionCommandEvent.class];
        pressed(what, seek ? ((MPChangePlaybackPositionCommandEvent *)e).positionTime : 0);
        return MPRemoteCommandHandlerStatusSuccess;
    }];
}

/// Call once. `f` is called on the main thread.
void palmsong_media_start(KeyPressed f) {
    pressed = f;
    dispatch_async(dispatch_get_main_queue(), ^{
        MPRemoteCommandCenter *c = MPRemoteCommandCenter.sharedCommandCenter;
        answer(c.playCommand, Play);
        answer(c.pauseCommand, Pause);
        answer(c.togglePlayPauseCommand, Toggle);
        answer(c.nextTrackCommand, Next);
        answer(c.previousTrackCommand, Prev);
        answer(c.changePlaybackPositionCommand, Seek);
        enable(NO);
    });
}

void palmsong_media_show(const char *title, const char *artist, const char *album, const char *image, double duration,
                         double position, bool playing) {
    NSMutableDictionary *d = [@{
        MPMediaItemPropertyPlaybackDuration : @(duration),
        MPNowPlayingInfoPropertyElapsedPlaybackTime : @(position),
        MPNowPlayingInfoPropertyPlaybackRate : @(playing ? 1 : 0),
        MPNowPlayingInfoPropertyMediaType : @(MPNowPlayingInfoMediaTypeAudio),
    } mutableCopy];
    d[MPMediaItemPropertyTitle] = text(title);
    d[MPMediaItemPropertyArtist] = text(artist);
    d[MPMediaItemPropertyAlbumTitle] = text(album);
    NSString *path = text(image);
    dispatch_async(dispatch_get_main_queue(), ^{
        if (path != coverPath && ![path isEqual:coverPath]) {
            coverPath = path;
            NSImage *i = path ? [[NSImage alloc] initWithContentsOfFile:path] : nil;
            cover = i.isValid ? [[MPMediaItemArtwork alloc] initWithBoundsSize:i.size requestHandler:^(CGSize s) { return i; }] : nil;
        }
        d[MPMediaItemPropertyArtwork] = cover;
        enable(YES);
        MPNowPlayingInfoCenter *c = MPNowPlayingInfoCenter.defaultCenter;
        c.nowPlayingInfo = d;
        c.playbackState = playing ? MPNowPlayingPlaybackStatePlaying : MPNowPlayingPlaybackStatePaused;
    });
}

/// Leave the media keys to other apps.
void palmsong_media_clear(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        MPNowPlayingInfoCenter *c = MPNowPlayingInfoCenter.defaultCenter;
        c.playbackState = MPNowPlayingPlaybackStateStopped;
        c.nowPlayingInfo = nil;
        enable(NO);
    });
}
