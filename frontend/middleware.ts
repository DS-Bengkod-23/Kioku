import { NextResponse } from "next/server";
import type { NextRequest } from "next/server";

const PUBLIC_PATHS = ["/", "/overview", "/login", "/register", "/forgot-password"];
// "/" (landing page) sengaja TIDAK ada di sini: user yang sudah login tetap boleh
// melihat landing page (untuk demo/berbagi link), dan halaman itu sendiri mengganti
// tombol Masuk/Daftar jadi "Buka Dashboard". Setelah login tetap diarahkan ke dashboard.
const AUTH_ONLY_PATHS = ["/login", "/register", "/forgot-password"];

export function middleware(request: NextRequest) {
  const { pathname } = request.nextUrl;

  // Skip auth di development
  if (process.env.NODE_ENV === "development" && process.env.NEXT_PUBLIC_SKIP_AUTH === "true") {
    return NextResponse.next();
  }

  const token = request.cookies.get("access_token")?.value;

  // Kalau sudah login, jangan bisa balik ke halaman auth
  if (AUTH_ONLY_PATHS.includes(pathname) && token) {
    return NextResponse.redirect(new URL("/meetings", request.url));
  }

  // Halaman publik — boleh tanpa login
  if (PUBLIC_PATHS.includes(pathname)) {
    return NextResponse.next();
  }

  // Halaman check-in publik (magic link, no auth)
  if (pathname.startsWith("/check-in")) {
    return NextResponse.next();
  }

  // Halaman reset password publik (link dari email, no auth) — lihat
  // plan/admin-role-frontend-handoff.md
  if (pathname.startsWith("/reset-password")) {
    return NextResponse.next();
  }

  // Halaman verifikasi email publik (link dari email, issue #39). Sengaja TIDAK
  // masuk AUTH_ONLY_PATHS: user yang sedang login juga membukanya saat
  // mengonfirmasi ganti email.
  if (pathname.startsWith("/verify-email")) {
    return NextResponse.next();
  }

  if (!token) {
    const loginUrl = new URL("/login", request.url);
    loginUrl.searchParams.set("redirect", pathname);
    return NextResponse.redirect(loginUrl);
  }

  return NextResponse.next();
}

export const config = {
  // Jalankan middleware di semua path kecuali aset statis
  matcher: [
    "/((?!_next/static|_next/image|favicon.ico|.*\\.(?:svg|png|jpg|jpeg|gif|webp)$).*)",
  ],
};
