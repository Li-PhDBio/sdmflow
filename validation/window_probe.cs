// Only inspect windows owned by the application instance launched for this test.
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

public static class SdmflowWindowProbe {
    private delegate bool EnumProc(IntPtr window, IntPtr arg);
    [DllImport("user32.dll")]
    private static extern bool EnumThreadWindows(uint id, EnumProc callback, IntPtr arg);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    private static extern int GetClassName(IntPtr w, StringBuilder s, int n);
    [DllImport("user32.dll")]
    private static extern IntPtr GetDlgItem(IntPtr w,int id);
    [DllImport("user32.dll", EntryPoint="GetWindowLongW")]
    private static extern int Style(IntPtr w,int key);
    [DllImport("user32.dll", EntryPoint="SendMessageTimeoutW", SetLastError=true)]
    private static extern IntPtr SendMessageTimeout(IntPtr w,uint code,IntPtr wp,IntPtr lp,uint flags,uint ms,out IntPtr value);

    private static IntPtr Find(Process process) {
        IntPtr found=IntPtr.Zero;
        process.Refresh();
        foreach(ProcessThread thread in process.Threads) {
            EnumThreadWindows((uint)thread.Id,delegate(IntPtr window,IntPtr arg) {
                uint owner;
                GetWindowThreadProcessId(window,out owner);
                if(owner!=(uint)process.Id) return true;
                var name=new StringBuilder(128);
                GetClassName(window,name,128);
                if(name.ToString()!="SdmflowDesktop") return true;
                found=window;
                return false;
            },IntPtr.Zero);
            if(found!=IntPtr.Zero) return found;
        }
        throw new Exception("Sdmflow window not found");
    }
    private static IntPtr Item(IntPtr window,int id) {
        var item=id==0 ? window : GetDlgItem(window,id);
        if(item==IntPtr.Zero) throw new Exception("Missing control "+id);
        return item;
    }
    private static int Send(IntPtr window,int id,uint code,int arg) {
        IntPtr result;
        if(SendMessageTimeout(Item(window,id),code,new IntPtr(arg),IntPtr.Zero,2,6000,out result)==IntPtr.Zero)
            throw new Exception("Unresponsive control "+id);
        return result.ToInt32();
    }
    private static void Visible(IntPtr window,int id,bool show) {
        if(((Style(Item(window,id),-16)&0x10000000)!=0)!=show)
            throw new Exception("Control visibility mismatch "+id);
    }
    private static void Reachable(IntPtr w,int id) {
        var bar=Item(w,170);
        IntPtr result;
        for(int step=0;step<65;step++){
            if((Style(Item(w,id),-16)&0x10000000)!=0) return;
            if(SendMessageTimeout(w,0x0115,new IntPtr(step==0?6:1),bar,2,6000,out result)==IntPtr.Zero)
                throw new Exception("Unresponsive scroll in workspace");
        }
        throw new Exception("No visible path to control "+id);
    }
    public static void Run(Process process) {
        if(!process.WaitForInputIdle(20000)) throw new Exception("Window loop timeout");
        var w=Find(process);
        try {
            Visible(w,3,true);
            for(int i=150;i<=155;i++) Visible(w,i,true);
            for(int i=1;i<=144;i++) Item(w,i);
            int[] entries={1,12,30,8,110};
            for(int i=0;i<5;i++){
                Send(w,0,0x0111,150+i);
                Reachable(w,entries[i]);
            }
            Send(w,0,0x0111,150);
            Send(w,0,0x0111,156);
            Reachable(w,12);
            Send(w,0,0x0111,156);
            Reachable(w,30);
            Reachable(w,54);
            if(Send(w,12,0x0146,0)<13) throw new Exception("Missing validation modes");
            Send(w,0,0x0111,54);
            Visible(w,3,false);
            Reachable(w,121);
            Send(w,0,0x0111,121);
            Reachable(w,122);
            Reachable(w,143);
            if(Send(w,143,0x0146,0)!=8 || Send(w,143,0x0147,0)!=0) throw new Exception("Training worker limits");
            Send(w,143,0x014e,3);
            Reachable(w,142);
            if(Send(w,142,0x0146,0)!=6) throw new Exception("Missing DNN choices");
            Send(w,142,0x014e,2);
            Reachable(w,141);
            if((Style(Item(w,141),-16)&0x08000000)==0 || Send(w,141,0x00f0,0)!=0)
                throw new Exception("Bigboss must remain unset for new projects");
            if(Send(w,122,0x00f0,0)!=0) throw new Exception("Manual mode must be the default");
            Reachable(w,137);
            Reachable(w,138);
            Send(w,0,0x0111,138);
            Send(w,122,0x00f5,0);
            Send(w,125,0x00f5,0);
            if(Send(w,141,0x00f0,0)!=0 || Send(w,122,0x00f0,0)!=1 || Send(w,125,0x00f0,0)!=1)
                throw new Exception("Checkbox did not change");
            Send(w,0,0x0111,126);
            if(Send(w,143,0x0147,0)!=0) throw new Exception("Worker count reset failed");
            if(Send(w,142,0x0147,0)!=0) throw new Exception("DNN reset failed");
            if(Send(w,122,0x00f0,0)!=0 || Send(w,125,0x00f0,0)!=0)
                throw new Exception("Reset failed");
            Send(w,0,0x0111,94);
            Visible(w,122,false);
            Visible(w,143,false);
            Reachable(w,116);
            Reachable(w,144);
            if(Send(w,96,0x0146,0)!=17) throw new Exception("Missing binary selection metrics");
            Send(w,0,0x0111,116);
            Reachable(w,117);
            Visible(w,144,false);
            if(Send(w,117,0x0146,0)!=41) throw new Exception("ODMAP field count");
            Send(w,0,0x0111,120);
            if(Send(w,117,0x0147,0)!=1) throw new Exception("ODMAP navigation");
            Send(w,0,0x0111,54);
            Visible(w,3,true);
            Visible(w,117,false);
            Reachable(w,121);
            Send(w,0,0x0111,151);
            Reachable(w,127);
            Send(w,0,0x0111,127);
            Reachable(w,128);
            Reachable(w,133);
            Reachable(w,135);
            Reachable(w,136);
            Reachable(w,139);
            Reachable(w,140);
            Send(w,128,0x00f5,0);
            if(Send(w,128,0x00f0,0)!=1) throw new Exception("Sampling toggle failed");
            Send(w,0,0x0111,134);
            if(Send(w,128,0x00f0,0)!=0) throw new Exception("Sampling reset failed");
            Send(w,0,0x0111,54);
            Send(w,0,0x0111,151);
            Reachable(w,127);
            Reachable(w,133);
            Send(w,0,0x0111,150);
            Visible(w,133,false);
            Visible(w,136,false);
            Visible(w,139,false);
            Visible(w,140,false);
        } finally {
            uint owner;
            GetWindowThreadProcessId(w,out owner);
            if(owner==(uint)process.Id) Send(w,0,0x0010,0);
        }
        if(!process.WaitForExit(10000) || process.ExitCode!=0) throw new Exception("Unexpected GUI exit");
    }
}
