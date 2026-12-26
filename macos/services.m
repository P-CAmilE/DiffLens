// OS functions outside the CPUI window and input APIs. All AppKit calls run on the main thread.
#import <AppKit/AppKit.h>
#import <mach/mach.h>
#import <CoreText/CoreText.h>

static NSArray<NSURL *> *fileURLs(NSPasteboard *pasteboard) {
    return [pasteboard readObjectsForClasses:@[NSURL.class]
                                     options:@{NSPasteboardURLReadingFileURLsOnlyKey: @YES}];
}

@interface DiffLensServices : NSObject
@end
@implementation DiffLensServices
- (void)openInDiffLens:(NSPasteboard *)board userData:(NSString *)data error:(NSString **)message {
    for (NSURL *url in fileURLs(board)) {
        if (![NSFileManager.defaultManager fileExistsAtPath:url.path])
            continue;
        NSError *error = nil;
        NSTask *task = [NSTask new];
        task.executableURL = NSBundle.mainBundle.executableURL;
        task.arguments = @[@"--single", url.path];
        // Like other direct launches of DiffLens, this bypasses LSEnvironment.
        NSMutableDictionary *environment = [NSProcessInfo.processInfo.environment mutableCopy];
        environment[@"MallocSpaceEfficient"] = @"1";
        task.environment = environment;
        [task launchAndReturnError:&error];
        if (error && message) *message = error.localizedDescription;
    }
}
@end

void difflens_register_services(void) {
    static DiffLensServices *provider;
    if (!provider && NSApp) {
        provider = [DiffLensServices new];
        NSApp.servicesProvider = provider;
    }
}

void difflens_clipboard_paths(void *context, void (*push)(void *, const char *)) {
    for (NSURL *url in fileURLs(NSPasteboard.generalPasteboard)) {
        const char *path = url.fileSystemRepresentation;
        if (path) push(context,path);
    }
}

double difflens_memory_mb(void) {
    task_vm_info_data_t info = {0};
    mach_msg_type_number_t count = TASK_VM_INFO_COUNT;
    kern_return_t result = task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&info, &count);
    return result == KERN_SUCCESS ? info.phys_footprint / (1024.0 * 1024.0) : 0;
}

// The terminal fallback order depends only on family names. Avoid opening every
// font file just to determine which families might contain prompt icons.
void difflens_font_names(void *context, void (*push)(void *, const char *)) {
    @autoreleasepool {
        NSArray<NSString *> *names = CFBridgingRelease(CTFontManagerCopyAvailableFontFamilyNames());
        for (NSString *name in names) {
            const char *value = name.UTF8String;
            if (value) push(context, value);
        }
    }
}

#import <Security/Security.h>

// The service and the origin together identify a key. Called on the AI worker thread.
static NSDictionary *keyQuery(const char *account) {
    return @{(__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
             (__bridge id)kSecAttrService: @"io.difflens.desktop.ai",
             (__bridge id)kSecAttrAccount: [NSString stringWithUTF8String:account]};
}

OSStatus difflens_read_key(const char *account, void *context,
                           void (*receive)(void *, const void *, size_t)) {
    @autoreleasepool {
        NSMutableDictionary *query = [keyQuery(account) mutableCopy];
        query[(__bridge id)kSecReturnData] = @YES;
        CFTypeRef result = NULL;
        OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &result);
        if (status == errSecItemNotFound) return errSecSuccess;
        if (status == errSecSuccess) {
            NSData *value = CFBridgingRelease(result);
            if (value.length) receive(context, value.bytes, value.length);
        }
        return status;
    }
}

OSStatus difflens_write_key(const char *account, const void *bytes, size_t length) {
    @autoreleasepool {
        NSDictionary *query = keyQuery(account);
        if (!bytes) {
            OSStatus status = SecItemDelete((__bridge CFDictionaryRef)query);
            return status == errSecItemNotFound ? errSecSuccess : status;
        }
        NSDictionary *values = @{(__bridge id)kSecValueData: [NSData dataWithBytes:bytes length:length]};
        OSStatus status = SecItemUpdate((__bridge CFDictionaryRef)query, (__bridge CFDictionaryRef)values);
        if (status != errSecItemNotFound) return status;
        NSMutableDictionary *item = [query mutableCopy];
        [item addEntriesFromDictionary:values];
        return SecItemAdd((__bridge CFDictionaryRef)item, NULL);
    }
}

// CPUI's OpenFolder dialog only permits a single directory.
bool difflens_pick_projects(const char *message, const char *prompt, void *context,
                            void (*push)(void *, const char *), void (*finish)(void *)) {
    if (!NSThread.isMainThread || !NSApp.keyWindow) return false;
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.canChooseDirectories = YES;
    panel.canChooseFiles = NO;
    panel.allowsMultipleSelection = YES;
    panel.prompt = [NSString stringWithUTF8String:prompt];
    panel.message = [NSString stringWithUTF8String:message];
    [panel beginSheetModalForWindow:NSApp.keyWindow completionHandler:^(NSModalResponse response) {
        if (response == NSModalResponseOK) {
            for (NSURL *url in panel.URLs) {
                const char *path = url.fileSystemRepresentation;
                if (path) push(context, path);
            }
        }
        finish(context);
    }];
    return true;
}

// The user can also enter or leave full screen with the window's green button.
int difflens_fullscreen(void) {
    if (!NSThread.isMainThread || !NSApp.mainWindow) return -1;
    return (NSApp.mainWindow.styleMask & NSWindowStyleMaskFullScreen) != 0;
}

// Menu callbacks only enqueue actions. No Rust window or workspace references
// escape a frame or survive a nested AppKit event loop.
typedef void (*MenuCallback)(const char *);
@interface DiffLensMenus : NSObject <NSMenuDelegate>
@property(nonatomic) MenuCallback dispatch;
@property(nonatomic, strong) NSMenu *root;
@property(nonatomic, strong) NSMenu *group;
@property(nonatomic, strong) NSMenu *section;
@end

// Only these application shortcuts stay with AppKit outside menu tracking.
// In particular, let AppKit handle Command-comma before IME processing.
static void restoreAppShortcut(NSMenuItem *item) {
    NSString *command = item.representedObject[0];
    if ([command isEqualToString:@"window.quit"]) {
        item.keyEquivalent = @"q";
    } else if ([command isEqualToString:@"app.settings"] && [item.representedObject[1] isEqualToString:@"⌘,"]) {
        item.keyEquivalent = @",";
        item.keyEquivalentModifierMask = NSEventModifierFlagCommand;
    } else {
        item.keyEquivalent = @"";
    }
}

@implementation DiffLensMenus
- (void)invoke:(NSMenuItem *)sender {
    self.dispatch([sender.representedObject[0] UTF8String]);
}
// Display configured shortcuts in the standard shortcut column while tracking.
- (void)menuWillOpen:(NSMenu *)menu {
    if ([menu.title isEqualToString:@"Git"]) self.dispatch("menu.git");
    for (NSMenuItem *item in menu.itemArray) {
        if (item.target != self) continue;
        NSString *label = item.representedObject[1];
        if (!label.length) continue;
        NSEventModifierFlags flags = 0;
        NSUInteger n = 0;
        for (; n < label.length; ++n) {
            unichar c = [label characterAtIndex:n];
            if (c == 0x2318) flags |= NSEventModifierFlagCommand;
            else if (c == 0x2325) flags |= NSEventModifierFlagOption;
            else if (c == 0x2303) flags |= NSEventModifierFlagControl;
            else if (c == 0x21E7) flags |= NSEventModifierFlagShift;
            else break;
        }
        NSString *key = [label substringFromIndex:n];
        if (key.length == 1) {
            item.keyEquivalent = key.lowercaseString;
            item.keyEquivalentModifierMask = flags;
        } else if ([key hasPrefix:@"F"] && key.length <= 3) {
            NSInteger f = [key substringFromIndex:1].integerValue;
            if (f >= 1 && f <= 24) {
                item.keyEquivalent = [NSString stringWithFormat:@"%C",(unichar)(NSF1FunctionKey + f - 1)];
                item.keyEquivalentModifierMask = flags;
            }
        }
    }
}
- (void)menuDidClose:(NSMenu *)menu {
    for (NSMenuItem *item in menu.itemArray) {
        if (item.target == self) restoreAppShortcut(item);
    }
}
@end

static DiffLensMenus *menus;
void difflens_begin_menu(MenuCallback dispatch) {
    menus = [DiffLensMenus new];
    menus.dispatch = dispatch;
    menus.root = [[NSMenu alloc] initWithTitle:@""];
}
void difflens_menu_item(int depth, const char *title, const char *action, const char *shortcut,
                        bool enabled, bool checked) {
    NSMenu *parent = depth == 0 ? menus.root : depth == 1 ? menus.group : menus.section;
    NSString *name = [NSString stringWithUTF8String:title];
    NSString *command = [NSString stringWithUTF8String:action];
    if (!name.length) {
        [parent addItem:NSMenuItem.separatorItem];
        return;
    }
    NSMenuItem *item = [parent addItemWithTitle:name action:NULL keyEquivalent:@""];
    if (!command.length || [command isEqualToString:@"menu.services"]) {
        NSMenu *child = [[NSMenu alloc] initWithTitle:name];
        item.submenu = child;
        if (command.length) {
            NSApp.servicesMenu = child;
            return;
        }
        child.autoenablesItems = NO;
        child.delegate = menus;
        if (depth == 0) menus.group = child;
        else menus.section = child;
        return;
    }
    item.enabled = enabled;
    if (checked) item.state = NSControlStateValueOn;
    if ([command isEqualToString:@"app.hide"]) {
        item.action = @selector(hide:);
        item.keyEquivalent = @"h";
    } else if ([command isEqualToString:@"app.hideOthers"]) {
        item.action = @selector(hideOtherApplications:);
        item.keyEquivalent = @"h";
        item.keyEquivalentModifierMask = NSEventModifierFlagOption | NSEventModifierFlagCommand;
    } else if ([command isEqualToString:@"app.showAll"]) {
        item.action = @selector(unhideAllApplications:);
    } else {
        item.action = @selector(invoke:);
        item.target = menus;
        item.representedObject = @[command, [NSString stringWithUTF8String:shortcut]];
        restoreAppShortcut(item);
    }
}
void difflens_end_menu(void) {
    NSApp.mainMenu = menus.root;
}

bool difflens_menu_available(void) {
    return NSThread.isMainThread && NSApp != nil;
}
