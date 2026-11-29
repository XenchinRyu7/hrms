import React, { useState, useEffect, useCallback } from "react";
import {
  Lock,
  Mail,
  ArrowRight,
  Palette,
  Sun,
  Moon,
  ChevronDown,
  Eye,
  EyeOff,
} from "lucide-react";
import {
  Button,
  Input,
  Badge,
  DropdownMenu,
  DropdownMenuTrigger,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
} from "@etherealui/react";
import { AuthProvider, useAuth } from "../../lib/auth-context";
import {
  ThemeProvider,
  useTheme,
  THEME_OPTIONS,
} from "../../lib/theme-context";

interface LoginViewProps {
  onSuccess?: () => void;
}

export function LoginView({ onSuccess }: LoginViewProps) {
  const { login } = useAuth();
  const { mode, colorTheme, toggleMode, setColorTheme } = useTheme();

  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [isEmbedded, setIsEmbedded] = useState(false);

  const executeLogin = useCallback(
    async (loginEmail: string, loginPass: string) => {
      if (!loginEmail || !loginPass) return;
      setLoading(true);
      setError(null);
      try {
        await login(loginEmail, loginPass);

        // Notify parent application if running inside an iframe
        if (
          typeof window !== "undefined" &&
          window.parent &&
          window.parent !== window
        ) {
          window.parent.postMessage(
            {
              type: "HRMS_LOGIN_SUCCESS",
              email: loginEmail,
            },
            "*",
          );
        }

        if (onSuccess) {
          onSuccess();
        } else if (typeof window !== "undefined") {
          if (window.location.pathname === "/login") {
            window.location.href = "/";
          }
        }
      } catch (err: any) {
        setError(
          err.message ||
            "Login gagal. Silakan periksa email dan password Anda.",
        );
      } finally {
        setLoading(false);
      }
    },
    [login, onSuccess],
  );

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    await executeLogin(email, password);
  };

  useEffect(() => {
    if (typeof window === "undefined") return;

    // Detect if page is embedded in an iframe or requested via ?embed=true
    const inIframe = window.self !== window.top;
    const urlParams = new URLSearchParams(window.location.search);
    const embedParam = urlParams.get("embed") || urlParams.get("embedded");
    if (inIframe || embedParam === "true" || embedParam === "1") {
      setIsEmbedded(true);
    }

    // 1. Read query parameters for credential prefill and auto-login
    const queryEmail =
      urlParams.get("email") ||
      urlParams.get("username") ||
      urlParams.get("user") ||
      urlParams.get("u") ||
      "";
    const queryPass =
      urlParams.get("password") ||
      urlParams.get("pass") ||
      urlParams.get("pwd") ||
      urlParams.get("p") ||
      "";
    const autoParam =
      urlParams.get("auto") ||
      urlParams.get("autologin") ||
      urlParams.get("auto_login");
    const shouldAutoLogin = autoParam === "true" || autoParam === "1";

    if (queryEmail) setEmail(queryEmail);
    if (queryPass) setPassword(queryPass);

    if (shouldAutoLogin && queryEmail && queryPass) {
      executeLogin(queryEmail, queryPass);
    }

    // 2. Listen for postMessage from parent window (for iframe embed SSO)
    const handleMessage = (event: MessageEvent) => {
      if (!event.data || typeof event.data !== "object") return;

      const { type } = event.data;
      if (type === "HRMS_PREFILL_LOGIN" || type === "HRMS_SET_CREDENTIALS") {
        const msgEmail =
          event.data.email || event.data.username || event.data.user || "";
        const msgPass =
          event.data.password || event.data.pass || event.data.pwd || "";
        const msgAuto =
          event.data.autoLogin ?? event.data.auto ?? event.data.autologin;

        if (msgEmail) setEmail(msgEmail);
        if (msgPass) setPassword(msgPass);

        if (msgAuto && msgEmail && msgPass) {
          executeLogin(msgEmail, msgPass);
        }
      }
    };

    window.addEventListener("message", handleMessage);

    // Notify parent window that HRMS login view is mounted and ready
    if (inIframe && window.parent) {
      window.parent.postMessage({ type: "HRMS_READY" }, "*");
    }

    return () => {
      window.removeEventListener("message", handleMessage);
    };
  }, [executeLogin]);

  return (
    <div
      className={`min-h-screen bg-background text-foreground flex flex-col justify-between transition-colors duration-150 ${
        isEmbedded ? "p-3 sm:p-4 min-h-0 h-full" : "p-4 sm:p-6"
      }`}
    >
      {/* Top Header Bar with Theme Switcher */}
      <div className="flex items-center justify-between w-full max-w-[1920px] mx-auto py-2">
        <div className="flex items-center gap-2.5">
          <div className="h-8 w-8 rounded-lg bg-primary text-primary-foreground font-bold flex items-center justify-center text-xs tracking-wider shadow-sm">
            EH
          </div>
          <span className="font-bold text-sm tracking-tight text-foreground">
            EHMRS
          </span>
        </div>

        <div className="flex items-center gap-2">
          {/* Theme Switcher */}
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <button
                type="button"
                className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl border border-border bg-card hover:bg-muted text-xs cursor-pointer text-foreground transition shadow-sm"
                title="Pilih Tema Tampilan"
              >
                <Palette className="h-3.5 w-3.5 text-primary" />
                <span className="hidden md:inline capitalize font-medium text-[11px]">
                  {THEME_OPTIONS.find((t) => t.id === colorTheme)?.name ||
                    "Theme"}
                </span>
                <ChevronDown className="h-3 w-3 text-muted-foreground" />
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-52">
              <DropdownMenuLabel>Pilihan Tema</DropdownMenuLabel>
              {THEME_OPTIONS.map((t) => (
                <DropdownMenuItem
                  key={t.id}
                  onClick={() => setColorTheme(t.id)}
                  className="flex items-center justify-between text-xs cursor-pointer"
                >
                  <div className="flex items-center gap-2">
                    <span
                      className={`h-2.5 w-2.5 rounded-full ${t.previewClass}`}
                    />
                    <span>{t.name}</span>
                  </div>
                  {colorTheme === t.id && (
                    <Badge variant="primary" className="text-[9px]">
                      Active
                    </Badge>
                  )}
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>

          {/* Mode Dark/Light Toggle */}
          <button
            type="button"
            onClick={toggleMode}
            title={mode === "dark" ? "Mode Terang" : "Mode Gelap"}
            className="p-2 rounded-xl border border-border bg-card hover:bg-muted text-foreground transition cursor-pointer shadow-sm flex items-center justify-center"
          >
            {mode === "dark" ? (
              <Sun className="h-3.5 w-3.5 text-amber-400" />
            ) : (
              <Moon className="h-3.5 w-3.5 text-primary" />
            )}
          </button>
        </div>
      </div>

      {/* Main Login Card */}
      <div className="w-full max-w-md mx-auto my-auto space-y-6">
        {/* Brand Header */}
        <div className="text-center space-y-2">
          <div className="inline-flex items-center justify-center h-12 w-12 rounded-xl bg-primary text-primary-foreground font-bold text-lg shadow-sm mx-auto tracking-wider">
            EH
          </div>
          <h1 className="text-2xl font-bold tracking-tight text-foreground">
            Sign In to EHMRS
          </h1>
          <p className="text-xs text-muted-foreground">
            Human Resource Management System
          </p>
        </div>

        {/* Form Card */}
        <div className="rounded-2xl border border-border bg-card text-card-foreground p-6 sm:p-7 shadow-sm space-y-5">
          {error && (
            <div className="p-3 rounded-xl bg-destructive/10 border border-destructive/30 text-destructive text-xs">
              {error}
            </div>
          )}

          <form onSubmit={handleSubmit} className="space-y-4">
            <div className="space-y-1.5">
              <label className="text-xs font-medium text-foreground flex items-center gap-1.5">
                <Mail className="h-3.5 w-3.5 text-muted-foreground" />
                <span>Email</span>
              </label>
              <Input
                type="email"
                required
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                placeholder="nama@ethereal.hr"
                className="w-full text-xs"
                autoComplete="email"
              />
            </div>

            <div className="space-y-1.5">
              <label className="text-xs font-medium text-foreground flex items-center gap-1.5">
                <Lock className="h-3.5 w-3.5 text-muted-foreground" />
                <span>Password</span>
              </label>
              <div className="relative">
                <Input
                  type={showPassword ? "text" : "password"}
                  required
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  placeholder="••••••••••••"
                  className="w-full text-xs pr-9"
                  autoComplete="current-password"
                />
                <button
                  type="button"
                  tabIndex={-1}
                  onClick={() => setShowPassword(!showPassword)}
                  className="absolute right-2.5 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground transition cursor-pointer p-0.5"
                  title={
                    showPassword ? "Sembunyikan password" : "Lihat password"
                  }
                  aria-label={
                    showPassword ? "Sembunyikan password" : "Lihat password"
                  }
                >
                  {showPassword ? (
                    <EyeOff className="h-3.5 w-3.5" />
                  ) : (
                    <Eye className="h-3.5 w-3.5" />
                  )}
                </button>
              </div>
            </div>

            <Button
              type="submit"
              variant="primary"
              disabled={loading}
              className="w-full text-xs py-2.5 font-semibold flex items-center justify-center gap-2 cursor-pointer mt-2 shadow-sm"
            >
              {loading ? (
                <span>Memproses...</span>
              ) : (
                <>
                  <span>Sign In</span>
                  <ArrowRight className="h-3.5 w-3.5" />
                </>
              )}
            </Button>
          </form>
        </div>

        <p className="text-center text-xs text-muted-foreground">
          &copy; {new Date().getFullYear()} EHMRS. All rights reserved.
        </p>
      </div>

      <div />
    </div>
  );
}

export function LoginPage() {
  return (
    <ThemeProvider>
      <AuthProvider>
        <LoginView />
      </AuthProvider>
    </ThemeProvider>
  );
}
