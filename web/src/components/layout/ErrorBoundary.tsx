// The last line under a page that throws while rendering: say so instead of going blank, and
// try again when the viewer navigates.
import { Component, type ComponentChildren } from "preact";
import { ErrorState } from "@/components/layout/ErrorState";
import { Button } from "@/components/ui/button";
import { Attention } from "@/icons";

export class ErrorBoundary extends Component<{ children?: ComponentChildren }, { message: string | null }> {
  state = { message: null as string | null };

  componentDidCatch(error: unknown) {
    this.setState({ message: error instanceof Error ? error.message : String(error) });
  }

  componentDidMount() {
    window.addEventListener("hashchange", this.retry);
  }

  componentWillUnmount() {
    window.removeEventListener("hashchange", this.retry);
  }

  retry = () => {
    if (this.state.message !== null) this.setState({ message: null });
  };

  render() {
    if (this.state.message === null) return this.props.children;
    return (
      <div className="mx-auto max-w-[640px] px-4 pt-12">
        <ErrorState icon={Attention} title="This page could not be drawn.">
          {this.state.message}
        </ErrorState>
        <Button variant="outline" size="sm" className="mt-3" onClick={() => location.reload()}>
          Reload
        </Button>
      </div>
    );
  }
}
