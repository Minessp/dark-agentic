import React from "react";
import ReactDOM from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import App from "./App";
import "./index.css";

const queryClient = new QueryClient({ defaultOptions: { queries: { refetchOnWindowFocus: false } } });

/** A render crash used to leave a permanently empty window; show the error and a way back instead. */
class Boundary extends React.Component<{ children: React.ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div style={{ height: "100%", display: "grid", placeItems: "center", padding: 24 }}>
        <div style={{ maxWidth: 520 }}>
          <h2 style={{ margin: 0, fontSize: 18 }}>Algo quebrou na tela</h2>
          <p style={{ color: "#9ca0ab", userSelect: "text", wordBreak: "break-word" }}>{String(this.state.error.message || this.state.error)}</p>
          <button
            onClick={() => location.reload()}
            style={{ background: "#f4f4f6", color: "#09090b", border: 0, borderRadius: 6, padding: "6px 14px", fontWeight: 600, cursor: "pointer" }}
          >
            Recarregar
          </button>
        </div>
      </div>
    );
  }
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Boundary>
      <QueryClientProvider client={queryClient}>
        <App />
      </QueryClientProvider>
    </Boundary>
  </React.StrictMode>,
);
