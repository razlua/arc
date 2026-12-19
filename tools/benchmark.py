import ctypes as c,subprocess,sys,os,time,statistics as st,hashlib
from ctypes import wintypes as t
W=t.HWND
u=c.windll.user32;g=c.windll.gdi32;k=c.windll.kernel32;pd=c.windll.pdh
u.SetProcessDPIAware()
exe=os.path.abspath('Arc.exe')
prog=u.FindWindowW('Progman',None)
def wall(last=0):return u.FindWindowExW(W(prog),W(last),'Static','Arc Wallpaper')
def tray():return u.FindWindowW('ArcLiveWallpaperController02',None)
def pid(h):
    x=t.DWORD();u.GetWindowThreadProcessId(W(h),c.byref(x));return x.value
def stats(p):
    ft=(t.FILETIME*4)()
    ph=t.HANDLE(int(p._handle))
    assert k.GetProcessTimes(ph,*[c.byref(d) for d in ft])
    b=(c.c_size_t*12)();b[0]=c.sizeof(b)
    assert c.windll.psapi.GetProcessMemoryInfo(ph,c.byref(b),c.sizeof(b))
    return sum(d.dwLowDateTime+2**32*d.dwHighDateTime for d in ft[2:])*1e-7,b[2]/1048576
class Item(c.Structure):_fields_=[('name',c.c_wchar_p),('status',t.DWORD),('value',c.c_double)]
class GPU:
    def __init__(self,id):
        self.pre='pid_'+str(id)+'_'
        self.q=t.HANDLE();self.h=t.HANDLE()
        assert not pd.PdhOpenQueryW(None,0,c.byref(self.q))
        assert not pd.PdhAddEnglishCounterW(self.q,r'\GPU Engine(*)\Utilization Percentage',0,c.byref(self.h))
        pd.PdhCollectQueryData(self.q)
    def sample(self):
        pd.PdhCollectQueryData(self.q)
        n=t.DWORD();size=t.DWORD()
        pd.PdhGetFormattedCounterArrayW(self.h,0x200,c.byref(size),c.byref(n),None)
        buf=c.create_string_buffer(size.value+65536);size.value=len(buf)
        if pd.PdhGetFormattedCounterArrayW(self.h,0x200,c.byref(size),c.byref(n),buf):return {}
        arr=c.cast(buf,c.POINTER(Item))
        samples={}
        for i in range(n.value):
            a=arr[i]
            if a.status<=1 and a.name.startswith(self.pre):
                name=a.name.split('engtype_')[-1].split('#')[0]
                samples[name]=max(samples.get(name,0.),a.value)
        return samples
    def close(self):pd.PdhCloseQuery(self.q)
def run(args,cases):
    assert not tray()
    before=wall()
    print('start',args,'prior',before,flush=True)
    p=subprocess.Popen([exe,'--measure']+args)
    h=0
    try:
        for i in range(70):
            time.sleep(.1)
            h=tray();test=wall(before)
            if h and pid(h)==p.pid and test and pid(test)==p.pid:break
        assert h and pid(h)==p.pid and test and pid(test)==p.pid,(p.poll(),h,test)
        def cmd(i):
            assert u.PostMessageW(W(h),0x111,i,0)
            time.sleep(.35)
        def count(which='Desktop'):return u.GetPropW(W(h),'Arc'+which+'Frames')
        for label in cases:
            if label=='mp4tray':cmd(5)
            time.sleep(3)
            assert wall(before)==test
            gpu=GPU(p.pid)
            base=count();pre=count('Preview');start=time.perf_counter();cpu,_=stats(p)
            samples=[];mem=[];num=[]
            for j in range(15):
                time.sleep(max(.001,start+j+1-time.perf_counter()))
                v,ws=stats(p);mem.append(ws);num.append(count());samples.append(gpu.sample())
            elapsed=time.perf_counter()-start;gpu.close()
            print(label, 'elapsed',elapsed,'cpu',(v-cpu)*100/os.cpu_count()/elapsed,'mean/peak MiB',st.mean(mem),max(mem),'gpu', {name:round(st.mean([s.get(name,0) for s in samples]),3) for name in set().union(*samples)},'samples',sum(bool(s) for s in samples),'frames',num[-1]-base,'preview',count('Preview')-pre,'1s range',min(y-x for x,y in zip([base]+num,num)),max(y-x for x,y in zip([base]+num,num)),flush=True)
        if 'mp4tray' in cases:
            cmd(2);pause=count();time.sleep(.7);print('pause delta',count()-pause);cmd(2);time.sleep(.45);print('resumed delta',count()-pause)
            cmd(1);time.sleep(.4);print('show preview',count('Preview'));cmd(5)
            print('duplicate quiet',subprocess.run([exe,'--startup'],timeout=3).returncode,tray()==h)
        cmd(3);assert not wall(before);print('stopped, prior untouched',wall()==before,flush=True)
    finally:
        if h and pid(h)==p.pid:u.PostMessageW(W(h),0x111,4,0)
        try:p.wait(timeout=3)
        except:p.terminate();p.wait()
        print('exit',p.returncode,'restored',wall()==before,flush=True)
if __name__=='__main__':
    assert all(os.path.isfile(f) for f in [exe,'test.png','bench.mp4']), 'Run the commands in BENCHMARKS.md first.'
    run(['bench.mp4'],['mp4open','mp4tray'])
    run(['--startup'],['giftray'])
    run(['--startup','test.png'],['pngtray'])
