/** A scheduler that runs nothing until told to, and can be made to fail. */
export class FakeScheduler {
  microtasks: (() => void)[] = [];
  frames: ((time: number) => void)[] = [];
  withdrawn = 0;
  fault: "throw" | "now" | null = null;

  microtask(job: () => void): void {
    if (this.fault === "throw") throw new Error("no queue");
    if (this.fault === "now") job();
    this.microtasks.push(job);
  }

  frame(job: (time: number) => void): () => void {
    if (this.fault === "throw") throw new Error("no frames");
    if (this.fault === "now") job(0);
    this.frames.push(job);
    return () => {
      this.withdrawn++;
    };
  }

  /** Run the microtasks now queued; says how many. */
  run(): number {
    const jobs = this.microtasks.splice(0);
    for (const job of jobs) job();
    return jobs.length;
  }

  tick(time: number): number {
    const jobs = this.frames.splice(0);
    for (const job of jobs) job(time);
    return jobs.length;
  }
}
