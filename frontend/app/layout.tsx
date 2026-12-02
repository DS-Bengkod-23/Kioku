import type { Metadata } from "next";
import { Inter, Sora } from "next/font/google";
import localFont from "next/font/local";
import "./globals.css";
import { cn } from "@/lib/utils";
import { Toaster } from "sonner";
import Providers from "./providers";

const inter = Inter({ subsets: ['latin'], variable: '--font-sans' });
const sora = Sora({ subsets: ['latin'], variable: '--font-display' });

const geistSans = localFont({
  src: "./fonts/GeistVF.woff",
  variable: "--font-geist-sans",
  weight: "100 900",
});

const geistMono = localFont({
  src: "./fonts/GeistMonoVF.woff",
  variable: "--font-geist-mono",
  weight: "100 900",
});

export const metadata: Metadata = {
  title: "Kioku",
  description: "Next.js frontend for Kioku",
};

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <html lang="id" className={cn("font-sans", inter.variable, sora.variable)}>
      <body className={`${geistSans.variable} ${geistMono.variable} antialiased`}>
        <Providers>
          {/* Notifikasi muncul dari kanan atas, tepat di bawah header (h-14 = 56px),
              supaya tidak menutupi navigasi. Tampilannya diatur di globals.css. */}
          <Toaster
            theme="light"
            position="top-right"
            offset={{ top: 68, right: 20 }}
            mobileOffset={{ top: 64, left: 12, right: 12 }}
            closeButton
            duration={3500}
          />
          {children}
        </Providers>
      </body>
    </html>
  );
}