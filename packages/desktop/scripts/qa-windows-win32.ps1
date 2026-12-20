param(
  [Parameter(Mandatory = $true, Position = 0)]
  [ValidateSet('inspect', 'hittest', 'capture', 'close')]
  [string]$Action,

  [Parameter(Position = 1)]
  [string]$Target,

  [Parameter(Position = 2)]
  [string]$Arg1,

  [Parameter(Position = 3)]
  [string]$Arg2
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$csharp = @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;

public static class TwirWin32Qa
{
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT
    {
        public int X;
        public int Y;
    }

    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    private const uint WM_NCHITTEST = 0x0084;
    private const uint WM_CLOSE = 0x0010;
    private const uint PW_RENDERFULLCONTENT = 0x00000002;
    private const uint GA_ROOT = 2;
    private static readonly IntPtr DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = new IntPtr(-4);

    [DllImport("user32.dll")]
    private static extern bool SetProcessDpiAwarenessContext(IntPtr value);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowTextLengthW(IntPtr hWnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowTextW(IntPtr hWnd, StringBuilder lpString, int nMaxCount);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll")]
    private static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    private static extern bool GetClientRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    private static extern bool ClientToScreen(IntPtr hWnd, ref POINT lpPoint);

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern bool IsZoomed(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern bool IsIconic(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern bool SetCursorPos(int X, int Y);

    [DllImport("user32.dll")]
    private static extern IntPtr SendMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern bool PostMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);

    [DllImport("user32.dll")]
    private static extern IntPtr GetAncestor(IntPtr hWnd, uint gaFlags);

    public static void InitDpi()
    {
        try
        {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        catch
        {
            // Ignore on older Windows versions where per-monitor v2 is unavailable.
        }
    }

    public static IntPtr FindWindowByTitle(string title, int pid)
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hWnd, lParam) =>
        {
            if (!IsWindowVisible(hWnd)) return true;
            if (GetAncestor(hWnd, GA_ROOT) != hWnd) return true;
            uint winPid;
            GetWindowThreadProcessId(hWnd, out winPid);
            if (pid > 0 && winPid != (uint)pid) return true;
            int len = GetWindowTextLengthW(hWnd);
            if (len <= 0) return true;
            var sb = new StringBuilder(len + 1);
            GetWindowTextW(hWnd, sb, sb.Capacity);
            if (sb.ToString() == title)
            {
                found = hWnd;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    public static Dictionary<string, object> Inspect(IntPtr hWnd)
    {
        RECT winRect;
        RECT clientRect;
        if (!GetWindowRect(hWnd, out winRect)) throw new Exception("GetWindowRect failed");
        if (!GetClientRect(hWnd, out clientRect)) throw new Exception("GetClientRect failed");
        POINT clientOrigin = new POINT { X = 0, Y = 0 };
        if (!ClientToScreen(hWnd, ref clientOrigin)) throw new Exception("ClientToScreen failed");
        uint dpi = GetDpiForWindow(hWnd);
        if (dpi == 0) dpi = 96;

        var winRectMap = new Dictionary<string, int>
        {
            { "left", winRect.Left },
            { "top", winRect.Top },
            { "right", winRect.Right },
            { "bottom", winRect.Bottom },
            { "width", winRect.Right - winRect.Left },
            { "height", winRect.Bottom - winRect.Top },
        };
        var clientOriginMap = new Dictionary<string, int>
        {
            { "x", clientOrigin.X },
            { "y", clientOrigin.Y },
        };
        var clientSizeMap = new Dictionary<string, int>
        {
            { "width", clientRect.Right - clientRect.Left },
            { "height", clientRect.Bottom - clientRect.Top },
        };

        return new Dictionary<string, object>
        {
            { "hwnd", hWnd.ToInt64() },
            { "dpi", (int)dpi },
            { "scaleFactor", dpi / 96.0 },
            { "zoomed", IsZoomed(hWnd) },
            { "iconic", IsIconic(hWnd) },
            { "windowRect", winRectMap },
            { "clientScreenOrigin", clientOriginMap },
            { "clientSize", clientSizeMap },
            { "topInset", clientOrigin.Y - winRect.Top },
            { "leftInset", clientOrigin.X - winRect.Left },
        };
    }

    public static string HitTestName(int code)
    {
        switch (code)
        {
            case -2: return "HTERROR";
            case -1: return "HTTRANSPARENT";
            case 0: return "HTNOWHERE";
            case 1: return "HTCLIENT";
            case 2: return "HTCAPTION";
            case 3: return "HTSYSMENU";
            case 8: return "HTMINBUTTON";
            case 9: return "HTMAXBUTTON";
            case 10: return "HTLEFT";
            case 11: return "HTRIGHT";
            case 12: return "HTTOP";
            case 13: return "HTTOPLEFT";
            case 14: return "HTTOPRIGHT";
            case 15: return "HTBOTTOM";
            case 16: return "HTBOTTOMLEFT";
            case 17: return "HTBOTTOMRIGHT";
            case 20: return "HTCLOSE";
            default: return "HT_" + code;
        }
    }

    public static Dictionary<string, object> HitTest(IntPtr hWnd, int clientX, int clientY)
    {
        POINT pt = new POINT { X = clientX, Y = clientY };
        if (!ClientToScreen(hWnd, ref pt)) throw new Exception("ClientToScreen failed");
        SetCursorPos(pt.X, pt.Y);
        int lparamValue = ((pt.Y & 0xFFFF) << 16) | (pt.X & 0xFFFF);
        int code = SendMessageW(hWnd, WM_NCHITTEST, IntPtr.Zero, new IntPtr(lparamValue)).ToInt32();
        return new Dictionary<string, object>
        {
            { "code", code },
            { "name", HitTestName(code) },
            { "clientX", clientX },
            { "clientY", clientY },
            { "screenX", pt.X },
            { "screenY", pt.Y },
        };
    }

    private static bool BitmapHasNonBlackPixels(Bitmap bmp)
    {
        int stepX = Math.Max(1, bmp.Width / 24);
        int stepY = Math.Max(1, bmp.Height / 24);
        for (int y = 0; y < bmp.Height; y += stepY)
        {
            for (int x = 0; x < bmp.Width; x += stepX)
            {
                Color c = bmp.GetPixel(x, y);
                if (c.R > 8 || c.G > 8 || c.B > 8) return true;
            }
        }
        return false;
    }

    public static Dictionary<string, object> Capture(IntPtr hWnd, string outputPath)
    {
        RECT winRect;
        RECT clientRect;
        if (!GetWindowRect(hWnd, out winRect)) throw new Exception("GetWindowRect failed");
        if (!GetClientRect(hWnd, out clientRect)) throw new Exception("GetClientRect failed");
        POINT clientOrigin = new POINT { X = 0, Y = 0 };
        if (!ClientToScreen(hWnd, ref clientOrigin)) throw new Exception("ClientToScreen failed");

        int width = Math.Max(1, winRect.Right - winRect.Left);
        int height = Math.Max(1, winRect.Bottom - winRect.Top);
        string method = "PrintWindow";

        SetForegroundWindow(hWnd);

        using (var bmp = new Bitmap(width, height, PixelFormat.Format32bppArgb))
        {
            bool captured = false;
            using (var g = Graphics.FromImage(bmp))
            {
                IntPtr hdc = g.GetHdc();
                try
                {
                    captured = PrintWindow(hWnd, hdc, PW_RENDERFULLCONTENT);
                }
                finally
                {
                    g.ReleaseHdc(hdc);
                }
            }

            if (!captured || !BitmapHasNonBlackPixels(bmp))
            {
                method = "CopyFromScreen";
                using (var g = Graphics.FromImage(bmp))
                {
                    g.CopyFromScreen(winRect.Left, winRect.Top, 0, 0, new Size(width, height), CopyPixelOperation.SourceCopy);
                }
            }

            bmp.Save(outputPath, ImageFormat.Png);
        }

        return new Dictionary<string, object>
        {
            { "path", outputPath },
            { "width", width },
            { "height", height },
            { "clientOffsetX", clientOrigin.X - winRect.Left },
            { "clientOffsetY", clientOrigin.Y - winRect.Top },
            { "clientWidth", clientRect.Right - clientRect.Left },
            { "clientHeight", clientRect.Bottom - clientRect.Top },
            { "method", method },
        };
    }

    public static void Close(IntPtr hWnd)
    {
        PostMessageW(hWnd, WM_CLOSE, IntPtr.Zero, IntPtr.Zero);
    }
}
'@

$assemblies = @('System.Drawing')
if ($PSVersionTable.PSEdition -eq 'Core') {
  $assemblies = @('System.Drawing.Common', 'System.Drawing.Primitives')
}
Add-Type -TypeDefinition $csharp -ReferencedAssemblies $assemblies
[TwirWin32Qa]::InitDpi()

switch ($Action) {
  'inspect' {
    $pidFilter = 0
    if ($Arg1) { $pidFilter = [int]$Arg1 }
    $hwnd = [TwirWin32Qa]::FindWindowByTitle($Target, $pidFilter)
    if ($hwnd -eq [IntPtr]::Zero) {
      Write-Output (@{ found = $false } | ConvertTo-Json -Compress)
      exit 0
    }
    $result = [TwirWin32Qa]::Inspect($hwnd)
    $result['found'] = $true
    Write-Output ($result | ConvertTo-Json -Depth 4 -Compress)
  }
  'hittest' {
    $hwnd = [IntPtr][Int64]$Target
    $result = [TwirWin32Qa]::HitTest($hwnd, [int]$Arg1, [int]$Arg2)
    Write-Output ($result | ConvertTo-Json -Depth 4 -Compress)
  }
  'capture' {
    $hwnd = [IntPtr][Int64]$Target
    $result = [TwirWin32Qa]::Capture($hwnd, $Arg1)
    Write-Output ($result | ConvertTo-Json -Depth 4 -Compress)
  }
  'close' {
    $hwnd = [IntPtr][Int64]$Target
    [TwirWin32Qa]::Close($hwnd)
    Write-Output (@{ closed = $true } | ConvertTo-Json -Compress)
  }
}
