import { useEffect, useState } from "react";
import { ChevronDown, Download, LogIn, LogOut, Settings } from "lucide-react";
import ribbonAsset from "./assets/porcelain-memory-ribbon.webp";
import { supabaseConfigured } from "../lib/bootstrap";
import { supabase } from "../lib/supabase";
import {
  DESKTOP_RELEASE_DOWNLOAD_URL,
  DESKTOP_RELEASE_PAGE_URL,
  DESKTOP_PUBLISHED_SIZE_LABEL,
  DESKTOP_PUBLISHED_VERSION,
  DESKTOP_PUBLISHED_BUNDLES_MODEL,
} from "../lib/release";
import type { User } from "@supabase/supabase-js";
import "./landing.css";

// Visual and copy rules for this page: src/landing/DESIGN.md and BRAND.md.
// Every statement about the product below must stay within BRAND.md,
// Governance > Claims. A row may be marked "ready" only when that file lists
// the claim as approved.

const PAGE_TITLE = "FUNG (ฟัง) — ถอดเสียงประชุมภาษาไทยบนเครื่องของคุณ";

type Readiness = "ready" | "trial";

const READINESS_LABEL: Record<Readiness, { mark: string; text: string }> = {
  ready: { mark: "●", text: "พร้อมใช้" },
  trial: { mark: "◐", text: "ทดลอง" },
};

const steps = [
  {
    title: "บันทึก",
    body: "อัดเสียงประชุมจากไมโครโฟนของเครื่องคุณ ไม่มีบอตเข้าห้องประชุม",
  },
  {
    title: "ถอดเสียง",
    body: "ถอดเสียงสดภาษาไทยบนเครื่องด้วย OpenThai Edge ซึ่งรันบน CPU โมเดลนี้รองรับภาษาไทยอย่างเดียว และไม่ใส่เครื่องหมายวรรคตอน",
  },
  {
    title: "สรุป",
    body: "สรุปด้วยโมเดลของคุณเอง ผ่าน Ollama ที่รันบนเครื่อง ตัวติดตั้งไม่มีโมเดลสรุปมาให้",
  },
];

const localItems = [
  "อัดเสียงจากไมโครโฟนของเครื่อง",
  "ถอดเสียงด้วย OpenThai Edge หรือ Whisper",
  "ส่งข้อความให้โปรแกรมโมเดลที่คุณติดตั้งเอง เช่น Ollama ผ่านที่อยู่ภายในเครื่อง",
  "เก็บไฟล์เสียง ข้อความถอดเสียง และสรุป",
];

const outboundPaths = [
  {
    to: "Hugging Face",
    what: "ดาวน์โหลดไฟล์โมเดลถอดเสียง ปลายทางเห็นหมายเลข IP และไฟล์ที่ขอ ไม่มีเสียงหรือข้อความประชุมแนบไป",
    when: "เมื่อคุณกดดาวน์โหลดและยืนยัน",
  },
  {
    to: "ผู้ให้บริการคลาวด์ที่คุณเลือก",
    what: "งานถอดเสียงหรือประมวลผลข้อความบางประเภท ส่งไป OpenAI, Anthropic หรือปลายทางที่คุณกำหนด",
    when: "ปิดอยู่ตามค่าเริ่มต้น เปิดเมื่อคุณเปิดเองและใส่คีย์ของคุณเอง",
  },
  {
    to: "บริการบัญชีของ FUNG",
    what: "อีเมล ชื่อที่แสดง และข้อมูลอุปกรณ์ ส่วนนี้ไม่ได้ออกแบบให้เก็บเสียงหรือข้อความประชุม",
    when: "เมื่อคุณเข้าสู่ระบบหรือจับคู่อุปกรณ์",
  },
  {
    to: "เครื่องมือที่คุณเชื่อมเอง",
    what: "รายการงานที่คุณยืนยันแล้ว เช่น ชื่องานและผู้รับผิดชอบ ไปยัง Trello, Notion หรือ Zuri Mission Control",
    when: "เมื่อคุณตั้งค่าบริการและกดส่ง",
  },
];

const ledger: Array<{ feature: string; readiness: Readiness; note: string }> = [
  {
    feature: "ติดตั้งบน Windows x64",
    readiness: "ready",
    note: "ทดสอบบนตัวติดตั้งแล้ว ตัวติดตั้งยังไม่มีลายเซ็นโค้ด",
  },
  {
    feature: "อัดเสียงจากไมโครโฟน",
    readiness: "ready",
    note: "ทดสอบบนตัวติดตั้งแล้ว",
  },
  {
    feature: "ถอดเสียงสดภาษาไทย",
    readiness: "ready",
    note: "ใช้ OpenThai Edge บน CPU รองรับภาษาไทยอย่างเดียว",
  },
  {
    feature: "สรุปการประชุมด้วยโมเดลของคุณเอง",
    readiness: "trial",
    note: "ต้องติดตั้ง Ollama และโมเดลเอง",
  },
  {
    feature: "อัดเสียงระบบ",
    readiness: "trial",
    note: "ยังไม่ได้ทดสอบบนตัวติดตั้งที่เผยแพร่ มีปัญหาที่ทราบเรื่องเวลาของช่องเสียง",
  },
  {
    feature: "ส่งออกข้อความและรายการงาน",
    readiness: "trial",
    note: "ยังไม่ได้ทดสอบบนตัวติดตั้งที่เผยแพร่",
  },
  {
    feature: "ถอดเสียงภาษาอื่นและนำเข้าไฟล์เสียงด้วย Whisper",
    readiness: "trial",
    note: "การดาวน์โหลดโมเดลนี้จากในแอปยังไม่ได้ทดสอบยืนยัน",
  },
  {
    feature: "อัดเสียงแยกรายแอป",
    readiness: "trial",
    note: "ยังไม่ผ่านการตรวจรับ",
  },
  {
    feature: "แยกผู้พูด",
    readiness: "trial",
    note: "เป็นส่วนเสริมที่ต้องเปิดใช้เอง ยังใช้ไลบรารีรุ่นที่มีประกาศช่องโหว่",
  },
];

const limits = [
  "ยังเป็น public beta ควรสำรองข้อมูลก่อนอัปเกรด",
  "ใช้ได้บน Windows x64 เท่านั้น",
  "ตัวติดตั้งยังไม่มีลายเซ็นโค้ด Windows SmartScreen อาจเตือน ตรวจ SHA-256 ก่อนติดตั้ง",
  DESKTOP_PUBLISHED_BUNDLES_MODEL
    ? "ตัวติดตั้งรุ่นนี้มีโมเดลถอดเสียงมาด้วย"
    : "ต้องดาวน์โหลดโมเดลถอดเสียงในแอปก่อนใช้ครั้งแรก ขนาดของแต่ละโมเดลอยู่ในบันทึกรุ่น",
  "การสรุปและถามตอบต้องมี Ollama และโมเดลที่คุณติดตั้งเอง",
  "เรายังไม่เผยแพร่ตัวเลขความแม่นยำ ลองกับเสียงของคุณเองได้ฟรี",
  "การขอความยินยอมอัดเสียงเป็นหน้าที่ของคุณ",
];

// A drawing of a finished recording, not live audio. The shape is fixed.
const exampleWaveform = Array.from({ length: 64 }, (_, index) => {
  const center = Math.abs(index - 32) / 32;
  return Math.round(22 + (1 - center) * 44 + Math.sin(index * 1.73) * 16);
});

const exampleTimeMarks = ["00:00", "00:10", "00:20", "00:30"];

function FungMark() {
  return (
    <svg className="landing-mark" viewBox="0 0 100 100" aria-hidden="true">
      <path
        fill="currentColor"
        fillRule="evenodd"
        d="M32 8H68A24 24 0 0 1 92 32V68A24 24 0 0 1 68 92H32A24 24 0 0 1 8 68V32A24 24 0 0 1 32 8ZM47 22H53A14 14 0 0 1 67 36V64A14 14 0 0 1 53 78H47A14 14 0 0 1 33 64V36A14 14 0 0 1 47 22Z"
      />
    </svg>
  );
}

function ReadinessLabel({ readiness }: { readiness: Readiness }) {
  const label = READINESS_LABEL[readiness];
  return (
    <span className={`readiness readiness-${readiness}`}>
      <span aria-hidden="true">{label.mark}</span> {label.text}
    </span>
  );
}

export function LandingPage() {
  useEffect(() => {
    const previousTitle = document.title;
    document.title = PAGE_TITLE;
    return () => {
      document.title = previousTitle;
    };
  }, []);

  const [user, setUser] = useState<User | null>(null);
  const [accountMenuOpen, setAccountMenuOpen] = useState(false);

  useEffect(() => {
    supabase.auth.getSession().then(({ data }) => {
      setUser(data.session?.user ?? null);
    });
  }, []);

  useEffect(() => {
    if (!accountMenuOpen) return;
    const close = () => setAccountMenuOpen(false);
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setAccountMenuOpen(false);
    };
    document.addEventListener("click", close);
    document.addEventListener("keydown", closeOnEscape);
    return () => {
      document.removeEventListener("click", close);
      document.removeEventListener("keydown", closeOnEscape);
    };
  }, [accountMenuOpen]);

  const handleLogin = () => {
    void supabase.auth.signInWithOAuth({
      provider: "google",
      options: { redirectTo: `${window.location.origin}/auth/callback` },
    });
  };

  const handleSignOut = () => {
    void supabase.auth.signOut().then(() => {
      setUser(null);
    });
  };

  const releaseLine = `FUNG v${DESKTOP_PUBLISHED_VERSION} · Windows x64 · public beta`;

  return (
    <main className="landing-page" data-fung-root="true" data-theme="light">
      <header className="landing-header">
        <a className="landing-brand" href="#top" aria-label="FUNG หน้าแรก">
          <FungMark />
          <span className="landing-wordmark">FUNG</span>
        </a>
        <nav className="landing-nav" aria-label="เมนูหลัก">
          <a href="#how-it-works">วิธีทำงาน</a>
          <a href="#data">ข้อมูลของคุณ</a>
          <a href="#download">ดาวน์โหลด</a>
        </nav>
        <div className="landing-account">
          {user ? (
            <div className="landing-account-menu">
              <button
                className="landing-account-toggle"
                type="button"
                aria-haspopup="true"
                aria-expanded={accountMenuOpen}
                aria-label="เมนูบัญชี"
                onClick={(event) => {
                  event.stopPropagation();
                  setAccountMenuOpen((open) => !open);
                }}
              >
                {user.user_metadata?.avatar_url ? (
                  <img src={user.user_metadata.avatar_url} alt="" referrerPolicy="no-referrer" />
                ) : (
                  <LogIn aria-hidden="true" size={16} />
                )}
                <ChevronDown aria-hidden="true" size={14} />
              </button>
              {accountMenuOpen && (
                <div className="landing-account-dropdown">
                  <a href="/app">
                    <Settings aria-hidden="true" size={15} /> ตั้งค่าบัญชี
                  </a>
                  <button type="button" onClick={handleSignOut}>
                    <LogOut aria-hidden="true" size={15} /> ออกจากระบบ
                  </button>
                </div>
              )}
            </div>
          ) : supabaseConfigured ? (
            <button className="landing-text-button" type="button" onClick={handleLogin}>
              <LogIn aria-hidden="true" size={15} /> เข้าสู่ระบบ
            </button>
          ) : null}
          <a className="landing-button landing-button-secondary landing-button-compact" href="/app">
            เปิด FUNG
          </a>
        </div>
      </header>

      <section id="top" className="landing-hero" aria-labelledby="landing-hero-title">
        <div className="landing-entry">
          <div className="landing-rail" aria-hidden="true" />
          <div className="landing-column">
            <p className="landing-meta">{releaseLine}</p>
            <h1 id="landing-hero-title">
              <span>ประชุมจบ</span> <span>งานเดินต่อ</span> <span>เสียงไม่ออกจากเครื่อง</span>
            </h1>
            <p className="landing-lede">
              FUNG (ฟัง) อัดและถอดเสียงประชุมภาษาไทยบนเครื่อง Windows ของคุณ แล้วสรุปด้วยโมเดลที่คุณเลือกเอง
              ตามค่าเริ่มต้น เสียงและข้อความประชุมอยู่บนเครื่องคุณ
              คลาวด์เป็นตัวเลือกที่คุณเปิดเองด้วยคีย์ของคุณเอง <a href="#data">ดูว่าข้อมูลไปไหนบ้าง</a>
            </p>
            <div className="landing-actions">
              <a className="landing-button landing-button-primary" href="#download">
                ดูข้อจำกัดและดาวน์โหลด
              </a>
              <a className="landing-button landing-button-secondary" href="#how-it-works">
                ดูวิธีทำงาน
              </a>
            </div>
          </div>
        </div>
        <img
          className="landing-ribbon"
          src={ribbonAsset}
          alt=""
          aria-hidden="true"
          width={1672}
          height={941}
          decoding="async"
        />
      </section>

      <section id="how-it-works" className="landing-section" aria-labelledby="landing-how-title">
        <div className="landing-entry">
          <p className="landing-rail landing-meta" aria-hidden="true">01</p>
          <div className="landing-column">
            <h2 id="landing-how-title">จากเสียงประชุม สู่งานที่ทำต่อได้</h2>
            <ol className="landing-steps">
              {steps.map((step) => (
                <li key={step.title}>
                  <h3>{step.title}</h3>
                  <p>{step.body}</p>
                </li>
              ))}
            </ol>
            <p>
              ส่วนอื่นของแอปและสถานะของแต่ละส่วนอยู่ใน <a href="#download">ตารางสถานะ</a>
            </p>
            <figure className="landing-example">
              <div className="landing-waveform" aria-hidden="true">
                {exampleWaveform.map((height, index) => (
                  <i key={index} style={{ height: `${height}%` }} />
                ))}
              </div>
              <div className="landing-time-marks landing-meta" aria-hidden="true">
                {exampleTimeMarks.map((mark) => (
                  <span key={mark}>{mark}</span>
                ))}
              </div>
              <figcaption className="landing-meta">ภาพวาดตัวอย่างของการบันทึกหนึ่งชิ้น ไม่ใช่เสียงจริง</figcaption>
            </figure>
          </div>
        </div>
      </section>

      <section id="data" className="landing-section" aria-labelledby="landing-data-title">
        <div className="landing-entry">
          <p className="landing-rail landing-meta" aria-hidden="true">02</p>
          <div className="landing-column">
            <h2 id="landing-data-title" className="landing-display-latin" lang="en">
              Local by default. Connected by choice.
            </h2>
            <p className="landing-lede">
              ตามค่าเริ่มต้น FUNG อัดเสียง ถอดเสียง และสรุปบนเครื่องของคุณ
              ทางหลักที่ข้อมูลออกจากเครื่องได้มีตามแผนภาพนี้
            </p>
          </div>
        </div>

        <figure className="landing-sheet landing-dataflow" aria-labelledby="landing-dataflow-caption">
          <div className="dataflow-local">
            <h3>เครื่องของคุณ</h3>
            <p className="path-label path-local">
              <i className="local-lamp" aria-hidden="true" /> อยู่บนเครื่องตามค่าเริ่มต้น
            </p>
            <ul>
              {localItems.map((item) => (
                <li key={item}>{item}</li>
              ))}
            </ul>
          </div>
          <ul className="dataflow-paths">
            {outboundPaths.map((path) => (
              <li key={path.to}>
                <span className="dataflow-connector" aria-hidden="true" />
                <div>
                  <h3>{path.to}</h3>
                  <p className="path-label path-optional">ออกจากเครื่อง: {path.when}</p>
                  <p>{path.what}</p>
                </div>
              </li>
            ))}
          </ul>
          <figcaption id="landing-dataflow-caption" className="landing-meta">
            เส้นทึบคือสิ่งที่อยู่บนเครื่อง เส้นประคือทางที่ออกจากเครื่องเมื่อคุณเปิดเอง
            อ้างอิงจากการอ่านโค้ดเป็นหลัก
          </figcaption>
        </figure>

        <div className="landing-entry">
          <div className="landing-rail" aria-hidden="true" />
          <div className="landing-column">
            <h3>สิ่งที่ FUNG ไม่ได้ควบคุม และสิ่งที่ยังไม่ได้พิสูจน์</h3>
            <ul className="landing-plain-list">
              <li>WebView2 ซึ่งเป็นตัวแสดงหน้าจอของ Microsoft ที่แอปใช้ อาจติดต่อบริการของ Microsoft เอง</li>
              <li>
                ถ้าคุณเลือกโมเดลชนิดที่โปรแกรมโมเดลประมวลผลบนคลาวด์
                ข้อความอาจออกจากเครื่องผ่านโปรแกรมนั้น ควรเลือกโมเดลที่ดาวน์โหลดไว้ในเครื่อง
              </li>
              <li>
                ส่วนทดลองบางส่วนมีทางออกจากเครื่องเพิ่ม เช่น ส่วนเสริมแยกผู้พูด การนำเข้าจาก Zoom
                และเครื่องมือเชื่อมต่อภายนอก หน้ารายละเอียดฉบับเต็มยังไม่ได้เผยแพร่
              </li>
              <li>เรายังไม่ได้ทดสอบด้วยเครื่องมือจับข้อมูลเครือข่ายครบทุกฟังก์ชันบนตัวติดตั้งที่เผยแพร่</li>
              <li>เรายังไม่ได้ทดสอบการอัดและสรุปโดยตัดอินเทอร์เน็ตทั้งหมด</li>
            </ul>
          </div>
        </div>
      </section>

      <section id="download" className="landing-section" aria-labelledby="landing-download-title">
        <div className="landing-entry">
          <p className="landing-rail landing-meta" aria-hidden="true">03</p>
          <div className="landing-column">
            <h2 id="landing-download-title">
              <span>สถานะของแต่ละส่วน</span> <span>และดาวน์โหลด</span>
            </h2>
            <p>
              ป้าย “ทดลอง” หมายถึงส่วนที่ยังไม่ผ่านการตรวจรับ สถานะนี้เป็นของรุ่น {DESKTOP_PUBLISHED_VERSION}
            </p>
          </div>
        </div>

        <div className="landing-sheet landing-ledger">
          <table role="table">
            <caption className="landing-meta">สถานะตามบันทึกรุ่น v{DESKTOP_PUBLISHED_VERSION}</caption>
            <thead role="rowgroup">
              <tr role="row">
                <th role="columnheader" scope="col">ส่วนของแอป</th>
                <th role="columnheader" scope="col">สถานะ</th>
                <th role="columnheader" scope="col">หมายเหตุ</th>
              </tr>
            </thead>
            <tbody role="rowgroup">
              {ledger.map((row) => (
                <tr key={row.feature} role="row">
                  <th role="rowheader" scope="row">
                    {row.feature}
                  </th>
                  <td role="cell">
                    <ReadinessLabel readiness={row.readiness} />
                  </td>
                  <td role="cell">{row.note}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>

        <div className="landing-entry">
          <div className="landing-rail" aria-hidden="true" />
          <div className="landing-column">
            <div className="landing-limits">
              <h3>สิ่งที่ควรรู้ก่อนติดตั้ง</h3>
              <ul>
                {limits.map((limit) => (
                  <li key={limit}>{limit}</li>
                ))}
              </ul>
            </div>

            <div className="landing-download">
              <h3>ดาวน์โหลด FUNG สำหรับ Windows</h3>
              <p className="landing-meta">
                v{DESKTOP_PUBLISHED_VERSION} · Windows x64 · ประมาณ {DESKTOP_PUBLISHED_SIZE_LABEL}
                {DESKTOP_PUBLISHED_BUNDLES_MODEL ? "" : " · ไม่รวมโมเดลถอดเสียง"}
              </p>
              <a className="landing-button landing-button-primary" href={DESKTOP_RELEASE_DOWNLOAD_URL}>
                <Download aria-hidden="true" size={17} /> ดาวน์โหลด FUNG สำหรับ Windows
              </a>
            </div>

            <div className="landing-checksum">
              <h3>ตรวจ SHA-256 ก่อนติดตั้ง</h3>
              <p>
                รันคำสั่งนี้ใน PowerShell แล้วเทียบค่ากับที่อยู่ใน{" "}
                <a href={DESKTOP_RELEASE_PAGE_URL}>บันทึกรุ่นบน GitHub</a>
              </p>
              <pre className="landing-meta">
                <code>Get-FileHash .\FUNG-windows-x64-setup.exe -Algorithm SHA256</code>
              </pre>
            </div>
          </div>
        </div>
      </section>

      <section className="landing-section landing-closing" aria-labelledby="landing-closing-title">
        <div className="landing-entry">
          <div className="landing-rail" aria-hidden="true" />
          <div className="landing-column">
            <h2 id="landing-closing-title">ฟังให้ครบ เก็บไว้กับคุณ</h2>
            <p>
              ทุกรุ่นมีรายการสิ่งที่ยังไม่ได้แก้และยังไม่ได้ทดสอบ{" "}
              <a href={DESKTOP_RELEASE_PAGE_URL}>อ่านบันทึกรุ่นล่าสุดบน GitHub</a>
            </p>
          </div>
        </div>
      </section>

      <footer className="landing-footer">
        <div className="landing-entry">
          <p className="landing-rail">
            <span className="landing-wordmark">FUNG</span>
          </p>
          <div className="landing-column">
            <p>FUNG อ่านว่า ฟัง</p>
            <p className="landing-meta">
              {releaseLine} · ข้อมูลในหน้านี้เป็นสถานะของรุ่นที่ระบุ ไม่ใช่คำรับรองผลลัพธ์
            </p>
            <nav aria-label="เมนูส่วนท้าย">
              <a href="#how-it-works">วิธีทำงาน</a>
              <a href="#data">ข้อมูลของคุณ</a>
              <a href="#download">ดาวน์โหลด</a>
            </nav>
          </div>
        </div>
      </footer>
    </main>
  );
}
