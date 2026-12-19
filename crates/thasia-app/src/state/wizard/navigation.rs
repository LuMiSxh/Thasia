use super::*;

impl WizardState {
    pub(crate) fn is_step_enabled(&self, step: WizardStepId) -> bool {
        match step {
            WizardStepId::VolumeReview => self.bundle != BundleMode::Flatten,
            _ => true,
        }
    }

    pub(crate) fn active_steps(&self) -> Vec<WizardStepId> {
        WizardStepId::ALL
            .into_iter()
            .filter(|&step| self.is_step_enabled(step))
            .collect()
    }

    pub(crate) fn can_go_back(&self) -> bool {
        if self.converting || self.current_step == WizardStepId::Convert {
            return false;
        }
        let steps = self.active_steps();
        steps
            .iter()
            .position(|&s| s == self.current_step)
            .is_some_and(|idx| idx > 0)
    }

    pub(crate) fn go_back(&mut self) -> bool {
        if !self.can_go_back() {
            return false;
        }
        let steps = self.active_steps();
        if let Some(idx) = steps.iter().position(|&s| s == self.current_step)
            && idx > 0
        {
            self.current_step = steps[idx - 1];
            return true;
        }
        false
    }

    pub(crate) fn advance_to_next(&mut self) -> Option<WizardStepId> {
        let steps = self.active_steps();
        let idx = steps.iter().position(|&s| s == self.current_step)?;
        self.completed_steps.insert(self.current_step);
        let next = *steps.get(idx + 1)?;
        self.current_step = next;
        if next == WizardStepId::VolumeReview && self.volume_sizes.is_empty() {
            self.volume_sizes = self.initial_volume_sizes();
        }
        Some(next)
    }

    /// Whether the source has been scanned into editable volumes.
    pub(crate) fn is_scanned(&self) -> bool {
        self.scan_result.is_some() && !self.page_edits.is_empty()
    }

    /// Everything that keeps `step` from advancing, in display order.
    pub(crate) fn blockers(&self, step: WizardStepId) -> Vec<Blocker> {
        match step {
            WizardStepId::Source => {
                let mut blockers = Vec::new();
                if self.source_path.trim().is_empty() {
                    blockers.push(Blocker::new(
                        BlockedField::Source,
                        "Choose a source folder or archive",
                    ));
                } else if let Some(message) = unsupported_archive_message(self.source_path.trim()) {
                    blockers.push(Blocker::new(BlockedField::Source, message));
                }
                if self.output_dir.trim().is_empty() {
                    blockers.push(Blocker::new(
                        BlockedField::OutputDir,
                        "Choose an output folder",
                    ));
                }
                if self.output_name.trim().is_empty() {
                    blockers.push(Blocker::new(
                        BlockedField::OutputName,
                        "Enter an output name",
                    ));
                }
                blockers
            }
            WizardStepId::VolumeReview => self.volume_assignment_blocker().into_iter().collect(),
            WizardStepId::Review => self.review_blocker().into_iter().collect(),
            WizardStepId::Format | WizardStepId::PageEditor | WizardStepId::Convert => Vec::new(),
        }
    }

    pub(crate) fn current_blockers(&self) -> Vec<Blocker> {
        self.blockers(self.current_step)
    }

    pub(crate) fn can_advance(&self) -> bool {
        !self.scanning
            && !self.converting
            && self.current_step != WizardStepId::Convert
            && self.current_blockers().is_empty()
    }

    /// Validates the current step, runs its commit hook and moves to the next step.
    /// Returns `None` when blocked or when the source still has to be scanned.
    pub(crate) fn advance_validated(&mut self) -> Option<WizardStepId> {
        if !self.can_advance() || (self.current_step == WizardStepId::Source && !self.is_scanned())
        {
            return None;
        }
        match self.current_step {
            WizardStepId::Format => self.reconcile_bundling(),
            WizardStepId::VolumeReview => self.commit_volume_assignment(),
            _ => {}
        }
        self.advance_to_next()
    }

    pub(crate) fn step_access(&self, target: WizardStepId) -> StepAccess {
        if target == self.current_step {
            return StepAccess::Current;
        }
        if self.converting {
            return StepAccess::Locked("Unavailable while a conversion is running".into());
        }
        if !self.is_step_enabled(target) {
            return StepAccess::Locked("Skipped while volumes are merged into one".into());
        }
        if target == WizardStepId::Convert {
            return StepAccess::Locked("Starts when you press Start Converting".into());
        }
        let steps = self.active_steps();
        let position = |step| steps.iter().position(|&s| s == step);
        let (Some(target_pos), Some(current_pos)) = (position(target), position(self.current_step))
        else {
            return StepAccess::Locked("Not available".into());
        };
        let passed = |step: &WizardStepId| self.completed_steps.contains(step);
        let reached = passed(&target)
            && steps[..target_pos]
                .iter()
                .all(|s| passed(s) || *s == self.current_step);
        if !reached {
            return StepAccess::Locked("Reach this step with Next first".into());
        }
        if target_pos > current_pos
            && let Some(blocker) = self.current_blockers().first()
        {
            return StepAccess::Locked(format!("Finish this step first: {}", blocker.message));
        }
        StepAccess::Reachable
    }

    /// Jumps to a reachable step, committing every step it passes on the way forward.
    /// Returns whether the current step changed.
    pub(crate) fn jump_to(&mut self, target: WizardStepId) -> bool {
        if self.step_access(target) != StepAccess::Reachable {
            return false;
        }
        let start = self.current_step;
        let steps = self.active_steps();
        let is_forward =
            steps.iter().position(|&s| s == target) > steps.iter().position(|&s| s == start);
        if is_forward {
            while self.current_step != target && self.advance_validated().is_some() {}
        } else {
            if start != WizardStepId::Convert && self.current_blockers().is_empty() {
                self.completed_steps.insert(start);
            }
            self.current_step = target;
        }
        self.current_step != start
    }
}
