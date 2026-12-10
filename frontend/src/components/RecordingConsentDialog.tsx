'use client';

import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { toast } from 'sonner';
import { DEFAULT_RECORDING_NOTICE, setRecordingConsentHandler } from '@/lib/recordingConsent';

/**
 * Asks, before every recording, whether everyone on the call has been told.
 * Mounted once in the root layout; recordings cannot start without it.
 */
export function RecordingConsentDialog() {
  const [open, setOpen] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const resolver = useRef<((value: boolean) => void) | null>(null);

  const finish = useCallback((value: boolean) => {
    resolver.current?.(value);
    resolver.current = null;
    setOpen(false);
    setConfirmed(false);
  }, []);

  useEffect(() => {
    setRecordingConsentHandler(
      () =>
        new Promise<boolean>((resolve) => {
          // A second request while one is open cancels the first.
          resolver.current?.(false);
          resolver.current = resolve;
          setConfirmed(false);
          setOpen(true);
        })
    );
    return () => {
      setRecordingConsentHandler(null);
      resolver.current?.(false);
      resolver.current = null;
    };
  }, []);

  const copyNotice = async () => {
    try {
      await navigator.clipboard.writeText(DEFAULT_RECORDING_NOTICE);
      toast.success('Notice copied. Paste it into the meeting chat.');
    } catch {
      toast.error('Could not copy. Select the text and copy it manually.');
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next) finish(false); }}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Before you record</DialogTitle>
          <DialogDescription>
            Many places require everyone on a call to agree to being recorded. Tell
            the other participants first, by saying it or pasting this into the chat.
          </DialogDescription>
        </DialogHeader>

        <div className="rounded-md border border-gray-200 bg-gray-50 p-3 text-sm text-gray-800">
          {DEFAULT_RECORDING_NOTICE}
        </div>
        <div>
          <Button type="button" variant="outline" size="sm" onClick={copyNotice}>
            Copy notice
          </Button>
        </div>

        <label className="flex items-start gap-2 text-sm text-gray-800">
          <input
            type="checkbox"
            className="mt-1"
            checked={confirmed}
            onChange={(event) => setConfirmed(event.target.checked)}
          />
          <span>Everyone on this call knows it is being recorded.</span>
        </label>

        <DialogFooter>
          <Button type="button" variant="outline" onClick={() => finish(false)}>
            Cancel
          </Button>
          <Button type="button" disabled={!confirmed} onClick={() => finish(true)}>
            Start recording
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
