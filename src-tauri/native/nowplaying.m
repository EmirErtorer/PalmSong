// What other apps play: title, artist, cover, position, and the buttons.
//
// macOS knows all this (it's behind the media keys), but since 15.4 it only
// tells programs that come with macOS. So PalmSong runs this library inside
// /usr/bin/perl (see `nowplaying.rs`). It uses MediaRemote, a private
// framework: everything is looked up by name, and if something is missing the
// library ends and PalmSong does without it.
//
// Output: a line of JSON whenever something changes, `{}` if nothing plays.
// Input, one command per line: `app <bundle id>` (empty: whatever app is
// playing), `play`, `pause`, `next`, `prev`, `seek <seconds>`.
// It ends when the input does, so it can't outlive PalmSong.

#import <Foundation/Foundation.h>
#import <dlfcn.h>
#import <objc/message.h>

@interface NSObject (MediaRemote)
+ (id)sharedWorkspace;
- (NSURL *)URLForApplicationWithBundleIdentifier:(NSString *)bundle;
+ (id)localOrigin;
+ (id)localNowPlayingPlayerPath;
- (id)client;
- (NSString *)bundleIdentifier;
- (NSString *)parentApplicationBundleIdentifier;
- (NSString *)displayName;
- (int)processIdentifier;
- (id)initWithOrigin:(id)origin client:(id)client player:(id)player;
- (id)initWithPlayerPath:(id)path;
- (void)requestNowPlayingInfoOnQueue:(dispatch_queue_t)q completion:(void (^)(NSDictionary *, NSError *))done;
- (void)requestNowPlayingItemArtworkOnQueue:(dispatch_queue_t)q completion:(void (^)(id, NSError *))done;
- (void)requestIsPlayingOnQueue:(dispatch_queue_t)q completion:(void (^)(BOOL, NSError *))done;
- (void)requestSupportedCommandsOnQueue:(dispatch_queue_t)q completion:(void (^)(NSArray *, NSError *))done;
- (unsigned)command;
- (BOOL)isEnabled;
- (NSData *)imageData;
- (void)sendCommand:(unsigned)command options:(NSDictionary *)o queue:(dispatch_queue_t)q completion:(void (^)(id))done;
@end

static dispatch_queue_t queue; // Everything below runs on it.
static Class Request, Path, Origin;
enum { Play = 0, Pause = 1, Next = 4, Prev = 5, Seek = 24 }; // MediaRemote's numbers.
static void (*getClients)(dispatch_queue_t, void (^)(NSArray *));
static NSString *coverDir;
static NSString *wanted;   // The chosen app's bundle id; nil: any.
static id current;         // Where commands go (an MRNowPlayingRequest).
static NSString *lastLine, *coverKey, *coverPath;
static NSUInteger round_;  // Answers to older questions are dropped.
static BOOL waiting;
static CFAbsoluteTime asked; // When the last command was sent.
static BOOL missed;        // Nothing was playing at the last look.

static NSString *bundleOf(id client) {
    NSString *parent = [client parentApplicationBundleIdentifier];
    return parent.length ? parent : [client bundleIdentifier];
}

/// Safari plays through a helper with another name.
static NSString *nameOf(id client) {
    NSString *parent = [client parentApplicationBundleIdentifier];
    if (parent.length) {
        dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", RTLD_NOW);
        NSURL *app = [[NSClassFromString(@"NSWorkspace") sharedWorkspace] URLForApplicationWithBundleIdentifier:parent];
        if (app) return app.lastPathComponent.stringByDeletingPathExtension;
    }
    return [client displayName] ?: @"";
}

static void say(NSDictionary *d) {
    NSData *json = [NSJSONSerialization dataWithJSONObject:d options:NSJSONWritingSortedKeys error:nil];
    NSString *line = [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding];
    if (!line || [line isEqual:lastLine]) return;
    lastLine = line;
    printf("%s\n", line.UTF8String);
    fflush(stdout);
}

static void dropCover(void) {
    if (coverPath) [NSFileManager.defaultManager removeItemAtPath:coverPath error:nil];
    coverPath = coverKey = nil;
}

static void lookSoon(void);

static void nothing(void) {
    // Some apps have no song for a moment between two.
    if (!missed && current) {
        missed = YES;
        return lookSoon();
    }
    current = nil;
    dropCover();
    say(@{});
}

/// Save the cover under a new name, so that the app doesn't show an old one.
static void keepCover(NSData *image, NSString *key) {
    dropCover();
    coverKey = key;
    if (image.length < 100) return;
    NSString *name = [NSString stringWithFormat:@"now-%@.img", NSUUID.UUID.UUIDString];
    NSString *path = [coverDir stringByAppendingPathComponent:name];
    if ([image writeToFile:path atomically:YES]) coverPath = path;
}

static NSString *text(NSDictionary *info, NSString *key) {
    id v = info[[@"kMRMediaRemoteNowPlayingInfo" stringByAppendingString:key]];
    return [v isKindOfClass:NSString.class] ? v : @"";
}

static double number(NSDictionary *info, NSString *key) {
    id v = info[[@"kMRMediaRemoteNowPlayingInfo" stringByAppendingString:key]];
    double x = [v isKindOfClass:NSNumber.class] ? [v doubleValue] : 0;
    return isfinite(x) ? x : 0;
}

static void ask(id client, NSUInteger mine) {
    id path = [[Path alloc] initWithOrigin:[Origin localOrigin] client:client player:nil];
    id request = [[Request alloc] initWithPlayerPath:path];
    [request requestNowPlayingInfoOnQueue:queue completion:^(NSDictionary *info, NSError *e) {
        if (mine != round_) return;
        NSString *title = text(info, @"Title");
        if (!title.length) return nothing();
        [request requestIsPlayingOnQueue:queue completion:^(BOOL playing, NSError *e2) {
            if (mine != round_) return;
            current = request;
            missed = NO;
            NSDate *at = info[@"kMRMediaRemoteNowPlayingInfoTimestamp"];
            NSMutableDictionary *d = [@{
                @"bundle" : bundleOf(client) ?: @"",
                @"app" : nameOf(client),
                @"title" : title,
                @"artist" : text(info, @"Artist"),
                @"album" : text(info, @"Album"),
                @"duration" : @(number(info, @"Duration")),
                @"elapsed" : @(number(info, @"ElapsedTime")),
                @"at" : @([at isKindOfClass:NSDate.class] ? at.timeIntervalSince1970 : 0),
                @"rate" : @(playing ? (number(info, @"PlaybackRate") ?: 1) : 0),
                @"playing" : @(playing),
            } mutableCopy];
            NSString *key = [@[ d[@"bundle"], title, d[@"artist"], d[@"album"], text(info, @"ArtworkIdentifier") ] componentsJoinedByString:@"\n"];
            [request requestSupportedCommandsOnQueue:queue completion:^(NSArray *commands, NSError *e3) {
                if (mine != round_) return;
                NSMutableSet *can = [NSMutableSet set];
                for (id c in commands)
                    if ([c isEnabled]) [can addObject:@([c command])];
                d[@"can_next"] = @([can containsObject:@(Next)]);
                d[@"can_prev"] = @([can containsObject:@(Prev)]);
                d[@"can_seek"] = @([can containsObject:@(Seek)]);
                if ([key isEqual:coverKey] && coverPath) {
                    d[@"cover"] = coverPath;
                    return say(d);
                }
                // The cover can come a moment after the title.
                say(d);
                [request requestNowPlayingItemArtworkOnQueue:queue completion:^(id art, NSError *e4) {
                    if (mine != round_) return;
                    keepCover([art imageData], key);
                    if (coverPath) d[@"cover"] = coverPath;
                    say(d);
                }];
            }];
        }];
    }];
}

/// PalmSong shows its own songs to macOS too, and can stay the last one that did.
static BOOL isPalmSong(id client) {
    return [client respondsToSelector:@selector(processIdentifier)] && [client processIdentifier] == getppid();
}

static void look(void) {
    NSUInteger mine = ++round_;
    if (!wanted) {
        id client = [[Request localNowPlayingPlayerPath] client];
        if (!client) return nothing();
        if (!isPalmSong(client)) return ask(client, mine);
        return getClients(queue, ^(NSArray *clients) {
            if (mine != round_) return;
            // The newest is last.
            for (id c in clients.reverseObjectEnumerator)
                if (!isPalmSong(c)) return ask(c, mine);
            nothing();
        });
    }
    getClients(queue, ^(NSArray *clients) {
        if (mine != round_) return;
        for (id c in clients)
            if ([bundleOf(c) isEqual:wanted] || [[c bundleIdentifier] isEqual:wanted]) return ask(c, mine);
        nothing();
    });
}

/// Several changes come at once when a song starts.
static void lookSoon(void) {
    if (waiting) return;
    waiting = YES;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (missed ? 600 : 60) * NSEC_PER_MSEC), queue, ^{
        waiting = NO;
        look();
    });
}

static void obey(NSString *line) {
    NSRange space = [line rangeOfString:@" "];
    NSString *word = space.length ? [line substringToIndex:space.location] : line;
    NSString *rest = space.length ? [line substringFromIndex:space.location + 1] : @"";
    if ([word isEqual:@"app"]) {
        wanted = rest.length ? rest : nil;
        current = nil;
        lastLine = nil;
        return look();
    }
    NSNumber *command = @{ @"play" : @(Play), @"pause" : @(Pause), @"next" : @(Next), @"prev" : @(Prev), @"seek" : @(Seek) }[word];
    if (!command || !current) return;
    NSDictionary *options = [word isEqual:@"seek"] ? @{ @"kMRMediaRemoteOptionPlaybackPosition" : @(rest.doubleValue) } : @{};
    asked = CFAbsoluteTimeGetCurrent();
    [current sendCommand:command.unsignedIntValue options:options queue:queue completion:^(id result) { lookSoon(); }];
    // PalmSong already shows what it asked for. Say how it is, in case the app
    // didn't do it.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), queue, ^{
        lastLine = nil;
        look();
    });
}

/// Called by perl. Never returns.
void palmsong_now_playing(void) {
    @autoreleasepool {
        coverDir = @(getenv("PALMSONG_COVERS") ?: "/tmp");
        void *mr = dlopen("/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote", RTLD_NOW);
        Request = NSClassFromString(@"MRNowPlayingRequest");
        Path = NSClassFromString(@"MRPlayerPath");
        Origin = NSClassFromString(@"MROrigin");
        getClients = dlsym(mr, "MRMediaRemoteGetNowPlayingClients");
        void (*tellMe)(dispatch_queue_t) = dlsym(mr, "MRMediaRemoteRegisterForNowPlayingNotifications");
        if (!mr || !getClients || !tellMe || ![Origin respondsToSelector:@selector(localOrigin)]
            || ![Request respondsToSelector:@selector(localNowPlayingPlayerPath)]
            || ![Path instancesRespondToSelector:@selector(initWithOrigin:client:player:)]
            || ![Request instancesRespondToSelector:@selector(initWithPlayerPath:)]
            || ![Request instancesRespondToSelector:@selector(requestNowPlayingInfoOnQueue:completion:)]
            || ![Request instancesRespondToSelector:@selector(requestIsPlayingOnQueue:completion:)]
            || ![Request instancesRespondToSelector:@selector(requestNowPlayingItemArtworkOnQueue:completion:)]
            || ![Request instancesRespondToSelector:@selector(requestSupportedCommandsOnQueue:completion:)]
            || ![Request instancesRespondToSelector:@selector(sendCommand:options:queue:completion:)])
            exit(3);
        queue = dispatch_queue_create("now playing", DISPATCH_QUEUE_SERIAL);
        tellMe(queue);
        [NSNotificationCenter.defaultCenter addObserverForName:nil object:nil queue:nil usingBlock:^(NSNotification *n) {
            if ([n.name hasPrefix:@"kMRMediaRemote"]) dispatch_async(queue, ^{ lookSoon(); });
        }];
        // Some apps change something without saying so.
        dispatch_source_t timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, queue);
        dispatch_source_set_timer(timer, DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC, NSEC_PER_SEC / 2);
        dispatch_source_set_event_handler(timer, ^{ look(); });
        dispatch_resume(timer);
        dispatch_async(dispatch_get_global_queue(0, 0), ^{
            char *line = NULL;
            size_t size = 0;
            ssize_t n;
            while ((n = getline(&line, &size, stdin)) > 0) {
                if (line[n - 1] == '\n') line[n - 1] = 0;
                NSString *s = @(line);
                if (s) dispatch_async(queue, ^{ obey(s); });
            }
            dispatch_sync(queue, ^{ dropCover(); });
            // The last command may still be on its way.
            if (CFAbsoluteTimeGetCurrent() - asked < 0.3) usleep(300000);
            exit(0);
        });
        [NSRunLoop.currentRunLoop addPort:NSPort.port forMode:NSDefaultRunLoopMode];
        while (true) [NSRunLoop.currentRunLoop runMode:NSDefaultRunLoopMode beforeDate:NSDate.distantFuture];
    }
}
