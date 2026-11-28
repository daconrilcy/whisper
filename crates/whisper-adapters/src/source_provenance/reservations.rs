use super::{
    DestinationReservation, SourceReservation, canonical_existing_directory, update, with_index,
};
use std::path::Path;

pub(crate) fn reserve_identity(
    registry_root: &Path,
    file_identity: &str,
    operation: whisper_core::ports::OperationIdentity,
) -> Result<(), String> {
    reserve_cascade_scope(registry_root, file_identity, &[], operation)
}

pub(crate) fn reserve_cascade_scope(
    registry_root: &Path,
    file_identity: &str,
    destinations: &[String],
    operation: whisper_core::ports::OperationIdentity,
) -> Result<(), String> {
    let mut destinations = destinations
        .iter()
        .map(|destination| canonical_existing_directory(destination))
        .collect::<Result<Vec<_>, _>>()?;
    destinations.sort();
    destinations.dedup();
    update(registry_root, |index| {
        let index = index.as_mut().ok_or_else(|| {
            "SourceProvenanceUnavailable: source index was not initialized at startup".to_owned()
        })?;
        if index.reservations.iter().any(|reservation| {
            reservation.file_identity == file_identity && reservation.operation != operation
        }) {
            return Err("Busy: une suppression réserve déjà cet audio".into());
        }
        if index.destination_reservations.iter().any(|reservation| {
            destinations.contains(&reservation.destination) && reservation.operation != operation
        }) {
            return Err("Busy: une destination est déjà réservée pour suppression".into());
        }
        if !index.reservations.iter().any(|reservation| {
            reservation.file_identity == file_identity && reservation.operation == operation
        }) {
            index.reservations.push(SourceReservation {
                file_identity: file_identity.to_owned(),
                operation,
            });
        }
        for destination in &destinations {
            if !index.destination_reservations.iter().any(|reservation| {
                reservation.destination == *destination && reservation.operation == operation
            }) {
                index.destination_reservations.push(DestinationReservation {
                    destination: destination.clone(),
                    operation,
                });
            }
        }
        index.reservations.sort_by(|left, right| {
            left.file_identity
                .cmp(&right.file_identity)
                .then(left.operation.job_id.0.cmp(&right.operation.job_id.0))
        });
        index.destination_reservations.sort_by(|left, right| {
            left.destination
                .cmp(&right.destination)
                .then(left.operation.job_id.0.cmp(&right.operation.job_id.0))
        });
        Ok(())
    })
}

pub(crate) fn release_reservation(
    registry_root: &Path,
    operation: whisper_core::ports::OperationIdentity,
) -> Result<(), String> {
    update(registry_root, |index| {
        let index = index.as_mut().ok_or_else(|| {
            "SourceProvenanceUnavailable: source index was not initialized at startup".to_owned()
        })?;
        index
            .reservations
            .retain(|reservation| reservation.operation != operation);
        index
            .destination_reservations
            .retain(|reservation| reservation.operation != operation);
        Ok(())
    })
}

pub(crate) fn transfer_reservation(
    registry_root: &Path,
    from: whisper_core::ports::OperationIdentity,
    to: whisper_core::ports::OperationIdentity,
) -> Result<(), String> {
    update(registry_root, |index| {
        let index = index.as_mut().ok_or_else(|| {
            "SourceProvenanceUnavailable: source index was not initialized at startup".to_owned()
        })?;
        if index.reservations.iter().any(|entry| {
            entry.operation == to
                && index.reservations.iter().any(|other| {
                    other.operation == from && other.file_identity != entry.file_identity
                })
        }) || index.destination_reservations.iter().any(|entry| {
            entry.operation == to
                && index
                    .destination_reservations
                    .iter()
                    .any(|other| other.operation == from && other.destination != entry.destination)
        }) {
            return Err("Busy: réservation de reprise déjà utilisée".into());
        }
        for entry in &mut index.reservations {
            if entry.operation == from {
                entry.operation = to;
            }
        }
        for entry in &mut index.destination_reservations {
            if entry.operation == from {
                entry.operation = to;
            }
        }
        Ok(())
    })
}

pub(crate) fn reservations(
    registry_root: &Path,
) -> Result<Vec<whisper_core::ports::OperationIdentity>, String> {
    with_index(registry_root, |index| {
        Ok(index
            .reservations
            .iter()
            .map(|reservation| reservation.operation)
            .collect())
    })
}
