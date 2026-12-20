# Generate colorful multi-size icons for CPU Control and CPU Monitor.
# Outputs: app.ico (CPU Control), cpu_monitor.ico, and preview PNGs.
Add-Type -AssemblyName System.Drawing

$code = @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;

public static class CpuIcons
{
    static GraphicsPath RoundRect(RectangleF r, float rad)
    {
        float d = rad * 2f;
        if (d <= 0.01f) d = 0.01f;
        var p = new GraphicsPath();
        p.AddArc(r.X, r.Y, d, d, 180, 90);
        p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
        p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
        p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
        p.CloseFigure();
        return p;
    }

    static Bitmap NewCanvas(int size, out Graphics g)
    {
        var bmp = new Bitmap(size, size, PixelFormat.Format32bppArgb);
        g = Graphics.FromImage(bmp);
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.PixelOffsetMode = PixelOffsetMode.HighQuality;
        g.CompositingQuality = CompositingQuality.HighQuality;
        g.InterpolationMode = InterpolationMode.HighQualityBicubic;
        g.Clear(Color.Transparent);
        return bmp;
    }

    static void DrawBackground(Graphics g, int size)
    {
        var rect = new RectangleF(0.5f, 0.5f, size - 1f, size - 1f);
        using (var path = RoundRect(rect, size * 0.23f))
        using (var fill = new LinearGradientBrush(new PointF(0, 0), new PointF(size, size),
            Color.FromArgb(255, 32, 40, 66), Color.FromArgb(255, 11, 14, 24)))
        {
            g.FillPath(fill, path);
            using (var border = new Pen(Color.FromArgb(110, 255, 255, 255), Math.Max(1f, size * 0.022f)))
                g.DrawPath(border, path);
        }
        using (var gloss = new LinearGradientBrush(new PointF(0, 0), new PointF(0, size * 0.55f),
            Color.FromArgb(60, 255, 255, 255), Color.FromArgb(0, 255, 255, 255)))
        using (var path = RoundRect(new RectangleF(size * 0.09f, size * 0.07f, size * 0.82f, size * 0.46f), size * 0.18f))
        {
            g.FillPath(gloss, path);
        }
    }

    public static Bitmap DrawControl(int size)
    {
        Graphics g;
        var bmp = NewCanvas(size, out g);
        DrawBackground(g, size);
        float s = size;
        float c = s / 2f;

        Color goldA = Color.FromArgb(255, 255, 214, 102);
        Color goldB = Color.FromArgb(255, 242, 148, 40);

        // pins
        float pinThick = Math.Max(1.2f, s * 0.055f);
        float pinLen = s * 0.115f;
        float body = s * 0.43f;
        float bodyX = (s - body) / 2f;
        float pinStart = bodyX - pinLen + s * 0.02f;
        float pinEnd = s - pinStart;
        float[] offsets = { -0.145f * s, 0f, 0.145f * s };
        using (var pinColor = new Pen(Color.FromArgb(255, 244, 184, 60), pinThick))
        {
            pinColor.StartCap = LineCap.Round;
            pinColor.EndCap = LineCap.Round;
            foreach (float off in offsets)
            {
                float y = c + off;
                float x1 = pinStart + s * 0.03f;
                float x2 = bodyX + s * 0.02f;
                g.DrawLine(pinColor, x1, y, x2, y);
                g.DrawLine(pinColor, s - x1, y, s - x2, y);
                float x = c + off;
                g.DrawLine(pinColor, x, x1, x, x2);
                g.DrawLine(pinColor, x, s - x1, x, s - x2);
            }
        }

        // chip body
        var coreRect = new RectangleF(bodyX, bodyX, body, body);
        using (var corePath = RoundRect(coreRect, s * 0.13f))
        using (var bodyBrush = new LinearGradientBrush(new PointF(bodyX, bodyX), new PointF(bodyX + body, bodyX + body), goldA, goldB))
        {
            g.FillPath(bodyBrush, corePath);
        }
        // inner dark bevel
        float inset = s * 0.045f;
        using (var innerPath = RoundRect(new RectangleF(bodyX + inset, bodyX + inset, body - 2 * inset, body - 2 * inset), s * 0.10f))
        using (var innerBrush = new LinearGradientBrush(new PointF(bodyX, bodyX), new PointF(bodyX + body, bodyX + body),
            Color.FromArgb(255, 34, 39, 60), Color.FromArgb(255, 14, 17, 30)))
        {
            g.FillPath(innerBrush, innerPath);
        }
        // letter C
        float em = s * 0.34f;
        using (var font = new Font("Segoe UI", em, FontStyle.Bold, GraphicsUnit.Pixel))
        using (var sf = new StringFormat { Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center })
        using (var textBrush = new LinearGradientBrush(new PointF(bodyX, bodyX), new PointF(bodyX + body, bodyX + body), goldA, goldB))
        {
            var textRect = new RectangleF(bodyX, bodyX - s * 0.015f, body, body);
            g.DrawString("C", font, textBrush, textRect, sf);
        }

        g.Dispose();
        return bmp;
    }

    public static Bitmap DrawMonitor(int size)
    {
        Graphics g;
        var bmp = NewCanvas(size, out g);
        DrawBackground(g, size);
        float s = size;
        float c = s / 2f;

        Color cyanHi = Color.FromArgb(255, 126, 243, 236);
        Color cyanLo = Color.FromArgb(255, 42, 160, 154);

        // stem
        float stemW = s * 0.15f;
        float stemTop = s * 0.17f;
        float stemBottom = s * 0.64f;
        var stemRect = new RectangleF(c - stemW / 2f, stemTop, stemW, stemBottom - stemTop);
        using (var stemPath = RoundRect(stemRect, stemW / 2f))
        using (var stemBrush = new LinearGradientBrush(new PointF(0, stemTop), new PointF(0, stemBottom), cyanHi, cyanLo))
        {
            g.FillPath(stemBrush, stemPath);
        }
        // bulb
        float bulbR = s * 0.17f;
        float bulbCy = s * 0.675f;
        using (var bulbBrush = new LinearGradientBrush(new PointF(c - bulbR, bulbCy - bulbR), new PointF(c + bulbR, bulbCy + bulbR), cyanHi, cyanLo))
        {
            g.FillEllipse(bulbBrush, c - bulbR, bulbCy - bulbR, bulbR * 2f, bulbR * 2f);
        }
        // inner highlight
        using (var hiBrush = new SolidBrush(Color.FromArgb(90, 255, 255, 255)))
        {
            g.FillEllipse(hiBrush, c - bulbR * 0.55f, bulbCy - bulbR * 0.62f, bulbR * 0.55f, bulbR * 0.40f);
        }
        using (var lineHi = new Pen(Color.FromArgb(75, 255, 255, 255), Math.Max(1f, s * 0.032f)))
        {
            lineHi.StartCap = LineCap.Round;
            lineHi.EndCap = LineCap.Round;
            g.DrawLine(lineHi, c - stemW * 0.18f, stemTop + stemW * 0.55f, c - stemW * 0.18f, stemBottom - stemW * 0.5f);
        }

        // gold ticks
        if (s >= 20f)
        {
            using (var tickPen = new Pen(Color.FromArgb(255, 244, 184, 60), Math.Max(1.1f, s * 0.045f)))
            {
                tickPen.StartCap = LineCap.Round;
                tickPen.EndCap = LineCap.Round;
                float tx1 = s * 0.70f;
                float tx2 = s * 0.81f;
                g.DrawLine(tickPen, tx1, s * 0.29f, tx2, s * 0.29f);
                g.DrawLine(tickPen, tx1, s * 0.40f, tx2 - s * 0.025f, s * 0.40f);
                g.DrawLine(tickPen, tx1, s * 0.51f, tx2 - s * 0.05f, s * 0.51f);
            }
        }

        g.Dispose();
        return bmp;
    }

    static byte[] MakeDibEntry(Bitmap bmp, out int width, out int height)
    {
        width = bmp.Width;
        height = bmp.Height;
        int w = width, h = height;
        var pixels = new byte[w * h * 4];
        var bd = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        try
        {
            for (int y = 0; y < h; y++)
                Marshal.Copy(IntPtr.Add(bd.Scan0, y * bd.Stride), pixels, y * w * 4, w * 4);
        }
        finally { bmp.UnlockBits(bd); }

        int andStride = ((w + 31) / 32) * 4;
        int andSize = andStride * h;
        int xorSize = w * h * 4;
        var ms = new MemoryStream();
        var bw = new BinaryWriter(ms);
        bw.Write((uint)40);
        bw.Write((int)w);
        bw.Write((int)(h * 2));
        bw.Write((short)1);
        bw.Write((short)32);
        bw.Write((uint)0);
        bw.Write((uint)(xorSize + andSize));
        bw.Write((int)0);
        bw.Write((int)0);
        bw.Write((uint)0);
        bw.Write((uint)0);
        // XOR bottom-up BGRA
        for (int row = 0; row < h; row++)
        {
            int srcRow = (h - 1 - row) * w * 4;
            bw.Write(pixels, srcRow, w * 4);
        }
        // AND mask bottom-up, 1 = transparent
        for (int row = 0; row < h; row++)
        {
            int srcRow = (h - 1 - row) * w * 4;
            var andRow = new byte[andStride];
            for (int x = 0; x < w; x++)
            {
                if (pixels[srcRow + x * 4 + 3] == 0)
                    andRow[x >> 3] |= (byte)(0x80 >> (x & 7));
            }
            bw.Write(andRow);
        }
        bw.Flush();
        return ms.ToArray();
    }

    public static void SaveIco(string path, int[] sizes, bool monitor)
    {
        var images = new List<byte[]>();
        var widths = new List<int>();
        var heights = new List<int>();
        foreach (int sz in sizes)
        {
            using (var bmp = monitor ? DrawMonitor(sz) : DrawControl(sz))
            {
                int w, h;
                images.Add(MakeDibEntry(bmp, out w, out h));
                widths.Add(w);
                heights.Add(h);
            }
        }
        var ms = new MemoryStream();
        var bw = new BinaryWriter(ms);
        bw.Write((short)0);
        bw.Write((short)1);
        bw.Write((short)sizes.Length);
        int offset = 6 + 16 * sizes.Length;
        for (int i = 0; i < sizes.Length; i++)
        {
            bw.Write((byte)(widths[i] >= 256 ? 0 : widths[i]));
            bw.Write((byte)(heights[i] >= 256 ? 0 : heights[i]));
            bw.Write((byte)0);
            bw.Write((byte)0);
            bw.Write((short)1);
            bw.Write((short)32);
            bw.Write((uint)images[i].Length);
            bw.Write((uint)offset);
            offset += images[i].Length;
        }
        foreach (var img in images) bw.Write(img);
        bw.Flush();
        File.WriteAllBytes(path, ms.ToArray());
    }

    public static void SavePreview(string path, bool monitor, int size)
    {
        using (var bmp = monitor ? DrawMonitor(size) : DrawControl(size))
            bmp.Save(path, ImageFormat.Png);
    }

    public static void SaveSheet(string path)
    {
        int width = 420, height = 160;
        using (var sheet = new Bitmap(width, height, PixelFormat.Format32bppArgb))
        using (var g = Graphics.FromImage(sheet))
        {
            g.Clear(Color.FromArgb(255, 197, 197, 200));
            g.SmoothingMode = SmoothingMode.AntiAlias;
            int[] sizes = { 16, 24, 32, 48, 64 };
            int x = 16;
            foreach (int sz in sizes)
            {
                using (var a = DrawControl(sz))
                using (var b = DrawMonitor(sz))
                {
                    g.DrawImage(a, x, 16, sz, sz);
                    g.DrawImage(b, x, 16 + 66, sz, sz);
                }
                x += sz + 18;
            }
            // large previews
            using (var a = DrawControl(96))
            using (var b = DrawMonitor(96))
            {
                g.DrawImage(a, 280, 10, 96, 96);
                g.DrawImage(b, 280, 10, 96, 96);
            }
            sheet.Save(path, ImageFormat.Png);
        }
    }
}
'@

Add-Type -TypeDefinition $code -ReferencedAssemblies System.Drawing

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$sizes = @(16, 24, 32, 48, 64, 128, 256)

[CpuIcons]::SaveIco((Join-Path $root "app.ico"), $sizes, $false)
[CpuIcons]::SaveIco((Join-Path $root "cpu_monitor.ico"), $sizes, $true)
[CpuIcons]::SavePreview((Join-Path $root "icon_control_256.png"), $false, 256)
[CpuIcons]::SavePreview((Join-Path $root "icon_monitor_256.png"), $true, 256)
[CpuIcons]::SaveSheet((Join-Path $root "icon_preview.png"))

Write-Host "Icons generated."
