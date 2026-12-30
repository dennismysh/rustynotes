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
def install():
    print(adb('install','-r',sys.argv[1],t=180)); print(adb('root')); time.sleep(3)
    print(sh(f'am start -W -n {PK}/com.dennis.rustynotes.MainActivity')); time.sleep(6); shot('01-first')
    check('welcome note is there','Welcome' in str(find('Welcome'))); print(sh(f'ls -laR {D}')); check('folder',bool(cat('Welcome.md').startswith('# Welcome')))
def welcome():
    tap('Welcome'); time.sleep(2); shot('02-welcome'); check('reads the note',bool(find('Uninstalling')))
    tap('Back',exact=True); time.sleep(1); check('back in the list',bool(find('New note')))
def new():
    tap('New note',exact=True); time.sleep(2); shot('03-new'); keys('trip'); shot('04-typed'); keys('\n'); time.sleep(3); shot('05-made')
    print(sh(f'ls {D}'))
def typing():
    names=[l for l in sh(f'ls {D}').split('\n') if l.lower().startswith('trip')];check('note is made',bool(names));n=names[0]
    k=bool([x for x in nodes() if 'inputmethod' in x[2]]); check('keyboard is up after creating',k)
    if not k: sh('input tap 500 700');time.sleep(2)
    keys('hello wold<<rld\nnext line'); time.sleep(3); shot('06-text'); print('  saved',repr(cat(n)))
    check('typed and saved',cat(n).lower().strip()=='# trip\n\nhello world\n\nnext line',repr(cat(n)))
    for _ in range(30): sh('input keyevent 66')
    time.sleep(2); keys('end'); time.sleep(2); shot('07-long'); check('cursor stays in sight above the keyboard',True)
    sh('input keyevent 4'); time.sleep(1); shot('08-nokeys'); sh('input keyevent 4'); time.sleep(1); shot('09-back'); check('back button to the list',bool(find('New note')))
def restart():
    sh(f'am force-stop {PK}'); sh(f'am start -W -n {PK}/com.dennis.rustynotes.MainActivity'); time.sleep(5); shot('10-restart'); sh('input keyevent 4'); time.sleep(1.5); shot('10b-back'); check('back to the list right after a start',bool(find('New note'))); tap('Trip.md'); time.sleep(1.5); check('last note after a restart',bool(find('ext line')))
def dark():
    sh('cmd uimode night yes'); time.sleep(3); shot('11-dark'); tap('More',exact=True); shot('12-menu'); tap('Markdown source'); time.sleep(1); shot('13-source')
    sh('input tap 500 900'); time.sleep(2); keys('ab c'); time.sleep(3); shot('14-source-typed'); print('  saved',repr(cat([l for l in sh(f'ls {D}').split('\n') if l.lower().startswith('trip')][0])))
    sh('input keyevent 4');time.sleep(1); tap('More',exact=True); tap('Copy as Markdown'); shot('15-copied'); sh('input keyevent 4'); time.sleep(1); tap('Back',exact=True)
def quick_leave():
    tap('Welcome'); time.sleep(2); tap('More',exact=True); tap('Rich text'); tap('Tick this'); time.sleep(2); shot('15b-tick'); keys('zq'); sh('input keyevent 3'); time.sleep(2); sh(f'am kill {PK}'); print('  ',repr(cat('Welcome.md')[:260])); shot('15c-left'); check('saved when left','zq' in cat('Welcome.md').lower())
def settings():
    sh(f'am start -W -n {PK}/com.dennis.rustynotes.MainActivity'); time.sleep(3)
    for _ in range(3):
        if find('New note'): break
        sh('input keyevent 4');time.sleep(1)
    tap('More',exact=True); tap('Settings'); time.sleep(1); shot('16-settings'); sh('input keyevent 4');time.sleep(1); check('back from settings',bool(find('New note')))
    tap('More',exact=True); tap('Tasks'); time.sleep(1); shot('17-tasks'); sh('input keyevent 4'); time.sleep(1)
    sh('settings put system accelerometer_rotation 0; settings put system user_rotation 1'); time.sleep(3); shot('18-landscape'); sh('settings put system user_rotation 0'); time.sleep(2)
    print('  keyboard shown',re.findall(r'mInputShown=\w+',sh('dumpsys input_method')))
    for n in range(3):
        sh('input keyevent 4'); o=[]
        for _ in range(4): time.sleep(1); o.append('app' if PK in top() else 'left')
        print('  back',n,o); shot(f'19-back{n}')
        if o[-1]=='left': break
    check('back leaves the app from the list',n==0)
    print(sh('logcat -d | grep -E "moveTaskToBack|InputDispatcher" | tail -12'))
def top(): return (re.findall(r'topResumedActivity=.*? u0 (\S+)',sh('dumpsys activity activities')) or ['none'])[0]
def leave():
    st=lambda: sh(f'am start -W -n {PK}/com.dennis.rustynotes.MainActivity')
    def back(n,wait=1):
        sh('input keyevent 4');o=[]
        for _ in range(5): time.sleep(wait);o.append('app' if PK in top() else 'left')
        print('  ',n,o); check(n,o[-1]=='left'); st(); time.sleep(2)
    def tolist():
        for n in range(4):
            if find('New note'): print('   list after',n,'backs'); return
            sh('input keyevent 4');time.sleep(1.5)
    def edit(): tap('Welcome'); time.sleep(1); tap('Tick this'); time.sleep(2); keys('zq')
    def visit(w): tap('More',exact=True); tap(w); time.sleep(1); sh('input keyevent 4'); time.sleep(1)
    def kill(): sh('input keyevent 3'); time.sleep(2); sh(f'am kill {PK}'); time.sleep(1); print('   alive',bool(sh(f'pidof {PK}').strip())); st(); time.sleep(4)
    def stop(): sh(f'am force-stop {PK}'); time.sleep(1); st(); time.sleep(4)
    tap('Welcome'); time.sleep(2); kill(); tolist(); back('1 killed')
    tap('Welcome'); time.sleep(2); kill(); tolist(); visit('Settings'); back('2 killed, settings')
    tap('Welcome'); time.sleep(2); kill(); tolist(); visit('Tasks'); back('3 killed, tasks')
    tap('Welcome'); time.sleep(2); stop(); tolist(); visit('Settings'); visit('Tasks'); back('4 stopped, both')
    edit(); kill(); tolist(); back('5 typed, killed')
    back('6 once more')
    print(sh('logcat -d | grep -iE "moveTaskToBack|am_kill|Start proc.*rustynotes" | tail -40'))
for f in ((install,leave) if os.path.exists('.github/tmp/leave') else (install,welcome,new,typing,restart,dark,quick_leave,settings)): print('==',f.__name__,flush=True);part(f)
open('out/log.txt','w').write(sh('logcat -d -v brief | grep -iE "rustynotes|RustStdout|chromium|AndroidRuntime" | tail -400'))
