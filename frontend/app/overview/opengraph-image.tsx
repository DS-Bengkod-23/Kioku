import { ImageResponse } from "next/og";

// Gambar preview saat link /overview dibagikan (WhatsApp, LinkedIn, X, dll).
// Sengaja tanpa kanji: font bawaan ImageResponse tidak punya huruf Jepang, dan
// memuat font dari internet saat build bisa gagal di lingkungan offline.

export const alt = "Kioku — Ingatan bersama untuk setiap rapat";
export const size = { width: 1200, height: 630 };
export const contentType = "image/png";

export default function OpengraphImage() {
  return new ImageResponse(
    (
      <div
        style={{
          width: "100%",
          height: "100%",
          display: "flex",
          flexDirection: "column",
          justifyContent: "space-between",
          padding: "72px 80px",
          background: "linear-gradient(135deg, #eef2ff 0%, #ffffff 45%, #f5f3ff 100%)",
          fontFamily: "sans-serif",
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: 18 }}>
          <div
            style={{
              width: 64,
              height: 64,
              borderRadius: 16,
              background: "linear-gradient(135deg, #6366f1, #7c3aed)",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              color: "white",
              fontSize: 34,
              fontWeight: 800,
            }}
          >
            K
          </div>
          <div style={{ display: "flex", fontSize: 40, fontWeight: 800, color: "#0f172a" }}>Kioku</div>
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 20 }}>
          <div style={{ display: "flex", fontSize: 26, color: "#6366f1", fontWeight: 700, letterSpacing: 2 }}>
            KIOKU · &quot;INGATAN&quot; DALAM BAHASA JEPANG
          </div>
          <div style={{ display: "flex", fontSize: 72, fontWeight: 800, color: "#0f172a", lineHeight: 1.1 }}>
            Ingatan bersama untuk setiap rapat.
          </div>
          <div style={{ display: "flex", fontSize: 30, color: "#475569", lineHeight: 1.4 }}>
            Jadwal, presensi, transkrip, ringkasan, dan action items dalam satu alur.
          </div>
        </div>

        <div style={{ display: "flex", fontSize: 24, color: "#64748b" }}>Self-hosted · Open source</div>
      </div>
    ),
    size
  );
}
