import subprocess as sp,time,re,html,sys,os
PK='com.dennis.rustynotes.test';D=f'/sdcard/Android/data/{PK}/files/Documents/Notes'
os.makedirs('out',exist_ok=True)
def adb(*a,t=60,**k):
    r=sp.run(['adb',*a],capture_output=True,timeout=t,**k);return r.stdout if k.get('raw') else r.stdout.decode(errors='replace')+r.stderr.decode(errors='replace')
def sh(c,t=60): return adb('shell',c,t=t)
def shot(n):
    open(f'out/{n}.png','wb').write(sp.run(['adb','exec-out','screencap','-p'],capture_output=True,timeout=60).stdout)
def nodes():
    for _ in range(4):
        sh('rm -f /sdcard/u.xml');o=sh('uiautomator dump --windows /sdcard/u.xml');x=sh('cat /sdcard/u.xml')
        if '<node' in x: break
        time.sleep(1)
    r=[]
    for m in re.finditer(r'<node ([^>]*)>',x):
        a=dict(re.findall(r'([\w-]+)="([^"]*)"',m[1]));b=list(map(int,re.findall(r'\d+',a.get('bounds','')))) or [0]*4
        r.append((html.unescape(a.get('text') or a.get('content-desc') or a.get('hint') or ''),a.get('class','').split('.')[-1],a.get('package',''),b))
    return r
def find(t,exact=False,pk=None):
    for _ in range(3):
        for n in nodes():
            if (n[0]==t if exact else t in n[0]) and (not pk or pk in n[2]) and n[3][2]>n[3][0]: return n
        time.sleep(1.5)
def tapxy(x,y): sh(f'input tap {x} {y}');time.sleep(1)
def tap(t,**k):
    n=find(t,**k)
    if not n: print('  NOT FOUND',t,[(x[0][:40],x[1]) for x in nodes() if x[0] and 'systemui' not in x[2] and 'inputmethod' not in x[2]][:40]);shot('ERR-'+re.sub(r'\W','',t));return False
    b=n[3];tapxy((b[0]+b[2])//2,(b[1]+b[3])//2);return True
def keys(s):
    ks={}
    for n in nodes():
        if 'inputmethod' in n[2] and n[0]: ks.setdefault(n[0].lower(),n[3])
    print('  keyboard has',len(ks))
    names={' ':['space','space english (us)'],'\n':['enter','return','newline','done','go'],'<':['delete','backspace']}
    for c in s:
        b=next((ks[k] for k in ks for w in names.get(c,[c]) if k==w),None)
        if not b: print('  no key',repr(c));continue
        sh(f'input tap {(b[0]+b[2])//2} {(b[1]+b[3])//2}');time.sleep(.12)
def cat(n): return sh(f'cat "{D}/{n}"')
def check(name,ok,info=''): print('ok  ' if ok else 'FAIL',name,'' if ok else info,flush=True)
def part(f):
    try: f()
    except Exception as e: print('FAIL',f.__name__,repr(e));shot('EXC-'+f.__name__)
print(sh('settings get secure default_input_method'),sh('dumpsys package com.google.android.webview | grep versionName'),sh('getprop ro.build.version.release'))
A=PK+'/com.dennis.rustynotes.MainActivity'
def top(): return (re.findall(r'topResumedActivity=.*? u0 (\S+)',sh('dumpsys activity activities')) or ['none'])[0]
def other(): sh('am start -W -a android.settings.SETTINGS');time.sleep(2)
# Not as root, which can share no files. `am` lets the app read only what is in -d, unlike a real share.
def share(x,typ='text/plain',act='SEND'): print('  ',sh(f"su 2000 am start -a android.intent.action.{act} -t {typ} {x} -n {A}").strip().split('\n')[-1]);time.sleep(3)
def media(f,mime):
    adb('push',f,'/sdcard/Pictures/');sh(f'content call --uri content://media --method scan_volume --arg external_primary');time.sleep(3)
    o=sh(f"content query --uri content://media/external/images/media --projection _id:_display_name:mime_type");print('  ',o.strip())
    return 'content://media/external/images/media/'+re.search(r'_id=(\d+), _display_name='+re.escape(os.path.basename(f)),o)[1]
def install():
    print(adb('install','-r',sys.argv[1],t=180)); print(adb('root')); time.sleep(3)
def cold():
    other(); share("--es android.intent.extra.SUBJECT 'A page about ferries' --es android.intent.extra.TEXT https://example.com/ferries"); time.sleep(5); shot('01-cold')
    check('share screen after a cold start',bool(find('Save to RustyNotes',pk=PK)) and bool(find('ferries',pk=PK)))
    tap('Save to inbox'); shot('02-toast'); time.sleep(1); check('back in the other app','settings' in top(),top())
    check('saved the link','[A page about ferries](https://example.com/ferries)' in cat('Inbox.md'),cat('Inbox.md'))
def warm():
    other(); share("--es android.intent.extra.TEXT 'Milk and eggs'"); shot('03-warm'); tap('Save to inbox'); check('text',"Milk and eggs" in cat('Inbox.md')); check('other app again','settings' in top(),top())
def pictures():
    from PIL import Image,ImageDraw
    import pillow_heif; pillow_heif.register_heif_opener()
    im=Image.new('RGB',(900,600),(40,110,160));ImageDraw.Draw(im).ellipse((250,100,650,500),fill=(240,200,60));im.save('sun.png');im.save('cam.heic')
    a,b=media('sun.png','image/png'),media('cam.heic','image/heic')
    other(); share(f'-d {a} --eu android.intent.extra.STREAM {a} --grant-read-uri-permission','image/png'); shot('04-picture'); tap('Save to inbox')
    print(sh(f'ls -l {D}')); check('picture saved','.png)' in cat('Inbox.md'),cat('Inbox.md'))
    other(); share(f'-d {b} --eu android.intent.extra.STREAM {b} --grant-read-uri-permission','image/heic'); shot('05-heic'); tap('Save to inbox'); check('heic became jpg','.jpg)' in cat('Inbox.md'),cat('Inbox.md'))
    other(); share(f'--eu android.intent.extra.STREAM file:///data/data/{PK}/rustynotes/config.json','image/png'); shot('06-own'); check('its own files stay out',not find('Save to inbox',pk=PK))
def drop():
    other(); share("--es android.intent.extra.TEXT 'Drop me'"); sh('input keyevent 4'); time.sleep(2); check('back drops and leaves','settings' in top() and 'Drop me' not in cat('Inbox.md'),top())
    sh(f'am start -W -n {A}'); time.sleep(2); check('list after dropping',bool(find('New note')))
def recents():
    other(); share("--es android.intent.extra.TEXT 'Only once'"); tap('Save to inbox'); sh(f'kill -9 $(pidof {PK})'); time.sleep(1); print('  pid',sh(f'pidof {PK}'))
    sh('input keyevent KEYCODE_APP_SWITCH'); time.sleep(3); shot('07-recents'); w=find('RustyNotes Test'); w and tapxy((w[3][0]+w[3][2])//2,(w[3][1]+w[3][3])//2) ; time.sleep(6); shot('08-from-recents')
    check('not shared again',PK in top() and not find('Save to inbox',pk=PK),top()); 
    if PK not in top(): sh(f'am start -W -n {A}'); time.sleep(4)
def killed():
    other(); share("--es android.intent.extra.TEXT 'Survivor'"); sh('input keyevent 3'); time.sleep(1); sh(f'kill -9 $(pidof {PK})'); time.sleep(1); print('  pid',sh(f'pidof {PK}')); sh(f'am start -W -n {A}'); time.sleep(6); shot('09-survivor'); check('waits after the app was ended',bool(find('Survivor',pk=PK)))
    tap('Save to inbox'); time.sleep(1); shot('10-stays'); check('stays in the app then',PK in top(),top())
def sheet():
    sh("am start -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT hello"); time.sleep(4); shot('11-sheet'); check('in the share sheet',bool(find('RustyNotes Test'))); sh('input keyevent 4'); time.sleep(1); sh('input keyevent 4')
def inbox():
    sh(f'am start -W -n {A}'); time.sleep(3); tap('Inbox',exact=True); time.sleep(2); shot('12-inbox'); 
    for n in range(2): tap('Next',exact=True)
    time.sleep(1); shot('13-inbox-picture'); tap('Task',exact=True); time.sleep(1); shot('14-filed'); print(sh(f'ls {D}'),repr(cat('Tasks.md'))); check('filed as a task',bool(cat('Tasks.md').startswith('# Tasks')))
    sh('input keyevent 4'); time.sleep(1); check('list after the inbox',bool(find('New note')))
def rename():
    tap('Welcome'); time.sleep(2); tap('More',exact=True); tap('Rename or move',exact=True); time.sleep(1); shot('15-rename'); keys('zz\n'); time.sleep(3); shot('16-renamed'); l=sh(f'ls {D}'); check('renamed','zz.md' in l.lower() and 'Welcome.md' not in l,l)
    tap('Back',exact=True); time.sleep(1); shot('17-list'); check('list has the new name',bool(find('zz.md') or find('Zz.md'))); check('and not the old one','Welcome.md' not in [n[0] for n in nodes()])
def delete():
    tap('z.md'); time.sleep(2); tap('More',exact=True); tap('Delete',exact=True); time.sleep(1); shot('18-deleted'); l=sh(f'ls {D}'); check('deleted','zz.md' not in l.lower(),l)
    time.sleep(4); check('gone from the list','zz.md' not in [n[0].lower() for n in nodes()])
    tap('More',exact=True); tap('Recently deleted'); time.sleep(1); shot('19-recent'); tap('Put back'); time.sleep(1); l=sh(f'ls {D}'); check('put back','zz.md' in l.lower(),l); sh('input keyevent 4'); time.sleep(1); shot('20-back'); check('in the list again','zz.md' in [n[0].lower() for n in nodes()])
def folders():
    tap('More',exact=True); tap('New folder'); time.sleep(1); keys('trips\n'); time.sleep(2); shot('21-folder'); check('folder made','trips' in sh(f'ls {D}').lower(),sh(f'ls {D}'))
    n=[x for x in nodes() if x[0].lower()=='more for trips']; check('folder is listed',bool(n)); b=n[0][3]; tapxy((b[0]+b[2])//2,(b[1]+b[3])//2); shot('22-menu'); tap('New note here'); time.sleep(1); shot('23-note'); keys('oslo\n'); time.sleep(3); l=sh(f'ls -R {D}'); check('note in the folder','oslo.md' in sh(f'ls {D}/*rips').lower(),l)
    sh('input keyevent 4'); time.sleep(1); tap('Back',exact=True); time.sleep(1); shot('24-list'); tap('z.md'); time.sleep(2); tap('More',exact=True); tap('Rename or move'); time.sleep(1); shot('25-move')
    sh('input keyevent 4'); time.sleep(1); n=[x for x in nodes() if x[1]=='Spinner' or x[0]=='Notes'][-1]; b=n[3]; tapxy((b[0]+b[2])//2,(b[1]+b[3])//2); shot('26-picker'); tap('Notes/',); time.sleep(1); tap('Save',exact=True); time.sleep(2); shot('27-moved'); l=sh(f'ls -R {D}'); check('note moved','zz.md' in sh(f'ls {D}/*rips').lower(),l)
for f in (install,cold,warm,pictures,drop,recents,killed,sheet,inbox,rename,delete,folders): print('==',f.__name__,flush=True);part(f)
open('out/log.txt','w').write(sh('logcat -d -v brief | grep -iE "rustynotes|RustStdout|UriGrant|Uri permission|chromium|AndroidRuntime" | tail -400'))
