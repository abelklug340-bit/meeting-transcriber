import React, { useEffect } from 'react';
import { Lock, Sparkles, Cpu } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { OnboardingContainer } from '../OnboardingContainer';
import { useOnboarding } from '@/contexts/OnboardingContext';

export function WelcomeStep() {
  const { goToStep, startBackgroundDownloads } = useOnboarding();

  // Start fetching the speech model while this screen is being read, so the
  // wait on the next one is shorter.
  useEffect(() => {
    startBackgroundDownloads({ includeParakeet: true, includeSummary: false }).catch((error) =>
      console.error('Failed to start the speech model download early:', error),
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const features = [
    {
      icon: Lock,
      title: 'Your data never leaves your device',
    },
    {
      icon: Sparkles,
      title: 'Call notes and hold-a-key dictation in one app',
    },
    {
      icon: Cpu,
      title: 'Works offline, no cloud required',
    },
  ];

  return (
    <OnboardingContainer
      title="Welcome to SpOken"
      description="Free dictation and call notes. Nothing leaves this computer."
      step={1}
      hideProgress={true}
    >
      <div className="flex flex-col items-center space-y-10">
        {/* Features Card */}
        <div className="w-full max-w-md glass-tile rounded-2xl p-6 space-y-4">
          {features.map((feature, index) => {
            const Icon = feature.icon;
            return (
              <div key={index} className="flex items-start gap-3">
                <div className="flex-shrink-0 mt-0.5">
                  <div className="w-5 h-5 rounded-full bg-gray-100 flex items-center justify-center">
                    <Icon className="w-3 h-3 text-gray-700" />
                  </div>
                </div>
                <p className="text-sm text-gray-700 leading-relaxed">{feature.title}</p>
              </div>
            );
          })}
        </div>

        {/* CTA Section */}
        <div className="w-full max-w-xs space-y-3">
          <Button
            // The setup overview only repeats what the download screen shows.
            onClick={() => goToStep(3)}
            className="w-full h-11 rounded-xl text-white font-medium bg-gradient-to-r from-blue-500 to-violet-500 hover:brightness-110 shadow-[0_10px_25px_rgba(79,70,229,0.3)]"
          >
            Get started
          </Button>
          <p className="text-xs text-center text-gray-500">One download, then you try it</p>
        </div>
      </div>
    </OnboardingContainer>
  );
}
